use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::attachments;
use crate::db;
use crate::error::CoreError;
use crate::model::{
    AgentSession, Attachment, Cycle, DEFAULT_PROJECT_ICON, ItemLink, Lane, LinkKind, MAX_ATTACHMENT_BYTES, Module,
    OutsideLink, PROJECT_COLORS, Pin, Project, TaskChange, TaskItem, TaskLabel, TaskStatus, TimeEntry, normalize_agent,
    normalized_key, normalized_theme_colors, required_text, suggested_key, validate_cycle_dates, validate_date,
};

const FORMAT: &str = "openboard";
/// Version 2 added lanes, version 3 project keys, task numbers, labels, and five priorities,
/// version 4 task types, cycles, and modules, version 5 project themes, version 6 sidebar pins, version 7 task history, version 8 archived tasks,
/// version 9 the agent that holds a task, version 10 commit metadata, version 11 history actor, version 12 work item links,
/// version 13 History outcomes and outside links, version 14 archived modules,
/// version 15 attachment metadata (files remain in `attachments/`), version 16 parent items,
/// version 17 logged time.
/// Older files still import:
/// tasks land in lanes by status and get keys and numbers on the way in, and projects get the
/// default theme.
const VERSION: u32 = 17;
const PARENT_VERSION: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    /// Deletes everything in the store, then loads the file.
    Replace,
    /// Adds items from the file and overwrites items that have the same id.
    Merge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ImportSummary {
    pub projects: u32,
    pub tasks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BundleSummary {
    pub projects: u32,
    pub tasks: u32,
    pub attachments_copied: u32,
    pub attachments_missing: u32,
}

pub(crate) struct PreparedBundle {
    pub(crate) json: String,
    pub(crate) attachments: Vec<Attachment>,
    pub(crate) task_ids: HashSet<String>,
}

struct TempDirGuard(Option<PathBuf>);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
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
    /// Version 15: local attachment metadata only; file bytes remain in `attachments/`.
    #[serde(default)]
    attachments: Vec<Attachment>,
    /// Version 17: logged time. A running timer stays on its device, like a claim.
    #[serde(default)]
    time_entries: Vec<TimeEntry>,
}

pub(crate) fn export(connection: &Connection) -> Result<String, CoreError> {
    export_projects(connection, None)
}

/// Writes the same file shape with only `project_id` in it, so it imports like any other export.
pub(crate) fn export_project(connection: &Connection, project_id: &str) -> Result<String, CoreError> {
    db::project(connection, project_id)?;
    export_projects(connection, Some(project_id))
}

fn build_export_file(connection: &Connection, only: Option<&str>) -> Result<ExportFile, CoreError> {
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
    let attachments = db::attachments(connection, None)?
        .into_iter()
        .filter(|a| exported_task_ids.contains(a.task_id.as_str()))
        .collect();
    let time_entries = db::time_entries(connection, None)?
        .into_iter()
        .filter(|entry| entry.ended_at.is_some() && exported_task_ids.contains(entry.task_id.as_str()))
        .collect();
    Ok(ExportFile {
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
        attachments,
        time_entries,
    })
}

fn export_projects(connection: &Connection, only: Option<&str>) -> Result<String, CoreError> {
    let file = build_export_file(connection, only)?;
    serde_json::to_string_pretty(&file).map_err(|error| CoreError::Storage { message: error.to_string() })
}

pub(crate) fn export_snapshot(
    connection: &Connection,
    only: Option<&str>,
) -> Result<(String, Vec<Attachment>, u32, u32), CoreError> {
    if let Some(project_id) = only {
        db::project(connection, project_id)?;
    }
    let file = build_export_file(connection, only)?;
    let json =
        serde_json::to_string_pretty(&file).map_err(|error| CoreError::Storage { message: error.to_string() })?;
    let projects = file.projects.len() as u32;
    let tasks = file.tasks.len() as u32;
    Ok((json, file.attachments, projects, tasks))
}

/// Writes a portable bundle directory (`data.json` + `attachments/<storage_key>`) atomically
/// via a sibling staging directory. Refuses to overwrite an existing path.
pub(crate) fn write_bundle(
    json: &str,
    attachments: &[Attachment],
    source_dir: Option<&Path>,
    destination: &Path,
    projects: u32,
    tasks: u32,
) -> Result<BundleSummary, CoreError> {
    if destination.as_os_str().is_empty() {
        return Err(CoreError::invalid("Bundle destination cannot be empty."));
    }
    match fs::symlink_metadata(destination) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => return Err(CoreError::invalid("Bundle destination already exists.")),
    }
    let parent = match destination.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;
    let staging = parent.join(format!(".openboard-bundle-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir(&staging)?;
    let mut guard = TempDirGuard(Some(staging.clone()));

    let mut data_file = File::create(staging.join("data.json"))?;
    data_file.write_all(json.as_bytes())?;
    data_file.sync_all()?;
    drop(data_file);

    let staging_attachments = staging.join("attachments");
    fs::create_dir(&staging_attachments)?;

    let mut attachments_copied = 0u32;
    let mut attachments_missing = 0u32;
    for attachment in attachments {
        let Some(dir) = source_dir else {
            attachments_missing += 1;
            continue;
        };
        let src_path = attachments::resolve_path(dir, &attachment.storage_key)?;
        match fs::symlink_metadata(&src_path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                attachments_missing += 1;
            }
            Err(error) => return Err(error.into()),
            Ok(_) => {
                let src_text =
                    src_path.to_str().ok_or_else(|| CoreError::invalid("Attachment path contains invalid Unicode."))?;
                attachments::copy_into_store(&staging_attachments, src_text, &attachment.storage_key)?;
                attachments_copied += 1;
            }
        }
    }

    fs::rename(&staging, destination)?;
    guard.0 = None;
    Ok(BundleSummary { projects, tasks, attachments_copied, attachments_missing })
}

/// Reads and validates `<source>/data.json` without touching the store or copying any files.
pub(crate) fn read_and_validate_bundle(source: &Path) -> Result<PreparedBundle, CoreError> {
    if source.as_os_str().is_empty() {
        return Err(CoreError::invalid("Bundle source path cannot be empty."));
    }
    let meta = fs::metadata(source)?;
    if !meta.is_dir() {
        return Err(CoreError::import("Bundle source must be a directory containing data.json."));
    }
    let data_path = source.join("data.json");
    let data_meta = fs::symlink_metadata(&data_path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            CoreError::import("Bundle directory is missing data.json.")
        } else {
            error.into()
        }
    })?;
    if data_meta.file_type().is_symlink() || !data_meta.is_file() {
        return Err(CoreError::import("Bundle data.json must be a regular file."));
    }
    let json = fs::read_to_string(&data_path)?;
    let file: ExportFile = serde_json::from_str(&json)
        .map_err(|error| CoreError::import(format!("This is not an OpenBoard export file ({error}).")))?;
    validate(&file)?;
    let task_ids = file.tasks.iter().map(|t| t.id.clone()).collect();
    Ok(PreparedBundle { json, attachments: file.attachments, task_ids })
}

/// Copies eligible attachment files from `<bundle_dir>/attachments/` into `target_dir`, returning
/// the keys newly created (for rollback cleanup if the DB import fails) plus copy/missing counts.
pub(crate) fn stage_bundle_attachments(
    bundle: &PreparedBundle,
    bundle_dir: &Path,
    target_dir: &Path,
    existing_tasks: &HashSet<String>,
    existing_keys: &HashMap<String, String>,
    mode: ImportMode,
) -> Result<(Vec<String>, u32, u32), CoreError> {
    let bundle_attachments = bundle_dir.join("attachments");
    let has_attachments_dir = match fs::symlink_metadata(&bundle_attachments) {
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(CoreError::import("Bundle attachments entry must be a regular directory."));
            }
            true
        }
    };

    let mut created_keys = Vec::new();
    let mut copied = 0u32;
    let mut missing = 0u32;
    let copy_result = (|| -> Result<(), CoreError> {
        for attachment in &bundle.attachments {
            let task_present = bundle.task_ids.contains(&attachment.task_id)
                || (mode == ImportMode::Merge && existing_tasks.contains(&attachment.task_id));
            if !task_present {
                continue;
            }
            if mode == ImportMode::Merge
                && existing_keys.get(&attachment.storage_key).is_some_and(|id| id != &attachment.id)
            {
                continue;
            }
            let dest_path = attachments::resolve_path(target_dir, &attachment.storage_key)?;
            match fs::symlink_metadata(&dest_path) {
                Ok(_) => continue,
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            if !has_attachments_dir {
                missing += 1;
                continue;
            }
            let src_path = attachments::resolve_path(&bundle_attachments, &attachment.storage_key)?;
            match fs::symlink_metadata(&src_path) {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    missing += 1;
                }
                Err(error) => return Err(error.into()),
                Ok(_) => {
                    let src_text = src_path
                        .to_str()
                        .ok_or_else(|| CoreError::invalid("Attachment path contains invalid Unicode."))?;
                    attachments::copy_into_store(target_dir, src_text, &attachment.storage_key)?;
                    created_keys.push(attachment.storage_key.clone());
                    copied += 1;
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = copy_result {
        attachments::remove_files_best_effort(Some(target_dir), &created_keys);
        return Err(error);
    }
    Ok((created_keys, copied, missing))
}

/// Before a replace empties the store: everything the file doesn't have is deleted, so the change feed
/// says so. A project's deletion covers its lanes, labels, cycles, modules, tasks, and pins.
/// Time entries a file brings in; one whose task isn't in it, that still runs, or that has no time is dropped.
fn imported_time(file: &ExportFile) -> impl Iterator<Item = &TimeEntry> {
    file.time_entries.iter().filter(|entry| entry.ended_at.is_some() && entry.seconds > 0)
}

fn record_replaced(connection: &Connection, file: &ExportFile) -> Result<(), CoreError> {
    let kept_tasks: HashSet<&str> = file.tasks.iter().map(|item| item.id.as_str()).collect();
    let kept: HashSet<&str> = file
        .projects
        .iter()
        .map(|item| item.id.as_str())
        .chain(file.lanes.iter().map(|item| item.id.as_str()))
        .chain(file.labels.iter().map(|item| item.id.as_str()))
        .chain(file.cycles.iter().map(|item| item.id.as_str()))
        .chain(file.modules.iter().map(|item| item.id.as_str()))
        .chain(kept_tasks.iter().copied())
        .chain(file.pins.iter().map(|item| item.id.as_str()))
        .chain(file.links.iter().map(|item| item.id.as_str()))
        .chain(file.outside_links.iter().map(|item| item.id.as_str()))
        .chain(
            imported_time(file).filter(|item| kept_tasks.contains(item.task_id.as_str())).map(|item| item.id.as_str()),
        )
        .collect();
    let kept_projects: HashSet<&str> = file.projects.iter().map(|project| project.id.as_str()).collect();
    for entity in ["project", "outside_link", "time", "link", "pin", "task", "label", "cycle", "module", "lane"] {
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
            "time" => "SELECT entry.id, task.project_id FROM task_time_entry entry JOIN task ON task.id = entry.task_id
                       WHERE entry.ended_at IS NOT NULL"
                .to_string(),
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
            "DELETE FROM task_time_entry; DELETE FROM attachment; DELETE FROM outside_link; DELETE FROM item_link; DELETE FROM task_change; DELETE FROM pin; DELETE FROM task; DELETE FROM label; \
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
    // So does the timer running here, if the file finished its task.
    if let Some(running) = db::running_timer(&transaction)? {
        let task = db::task(&transaction, &running.task_id)?;
        if task.archived_at.is_some() || db::lane(&transaction, &task.lane_id)?.status == TaskStatus::Done {
            db::stop_timer(&transaction, None)?;
        }
    }
    // Time entries come in by id; one whose task is missing is dropped too.
    for entry in imported_time(&file) {
        if db::task(&transaction, &entry.task_id).is_ok() {
            db::upsert_time_entry(&transaction, entry)?;
        }
    }
    // Second pass for parent_id so child tasks can appear before their parent in the file. Files
    // before parents know nothing of them: a task already in the store keeps its own.
    if file.version >= PARENT_VERSION {
        let mut wanted = Vec::new();
        for task in &file.tasks {
            let saved = db::task(&transaction, &task.id)?;
            if saved.parent_id != task.parent_id {
                if saved.parent_id.is_some() {
                    db::upsert_task(&transaction, &TaskItem { parent_id: None, ..saved })?;
                }
                wanted.extend(task.parent_id.as_ref().map(|parent_id| (task, parent_id)));
            }
        }
        for (task, parent_id) in wanted {
            // A parent of another project, or one that would close a loop, is left out.
            if crate::store::validate_parent(&transaction, &task.id, &task.project_id, parent_id).is_ok() {
                let saved = db::task(&transaction, &task.id)?;
                db::upsert_task(&transaction, &TaskItem { parent_id: Some(parent_id.clone()), ..saved })?;
            }
        }
    }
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
    // Attachments are local-only metadata in JSON exports: drop orphans and storage_key clashes.
    for attachment in &file.attachments {
        if db::task(&transaction, &attachment.task_id).is_err() {
            continue;
        }
        let clash = db::attachment_by_storage_key(&transaction, &attachment.storage_key)?
            .is_some_and(|existing| existing.id != attachment.id);
        if clash {
            continue;
        }
        let mime_type = if attachment.mime_type.trim().is_empty() {
            attachments::mime_type_for(&attachment.filename, &attachment.storage_key).to_string()
        } else {
            attachment.mime_type.clone()
        };
        let normalized =
            Attachment { filename: attachment.filename.trim().to_string(), mime_type, ..attachment.clone() };
        db::write_attachment(&transaction, &normalized)?;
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
    let existing = db::task(connection, &task.id).ok();
    // The file's own parent comes in once every task is here.
    let parent_id =
        existing.as_ref().filter(|saved| saved.project_id == task.project_id).and_then(|saved| saved.parent_id.clone());
    let mut placed =
        TaskItem { lane_id: lane.id, number, cycle_id, module_id, parent_id, ..task.clone() }.with_status(lane.status);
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
    let mut attachment_ids = HashSet::new();
    let mut storage_keys = HashSet::new();
    for attachment in &file.attachments {
        required_text(&attachment.id, "Attachment id").map_err(as_import_error)?;
        attachments::validate_filename(&attachment.filename).map_err(as_import_error)?;
        attachments::validate_storage_key(&attachment.storage_key).map_err(as_import_error)?;
        if !(0..=MAX_ATTACHMENT_BYTES).contains(&attachment.size_bytes) {
            return Err(CoreError::import(format!(
                "Attachment '{}' has an invalid size ({} bytes).",
                attachment.filename, attachment.size_bytes
            )));
        }
        if !attachment_ids.insert(attachment.id.as_str()) {
            return Err(CoreError::import(format!("Attachment id {} appears twice.", attachment.id)));
        }
        if !storage_keys.insert(attachment.storage_key.as_str()) {
            return Err(CoreError::import(format!(
                "Attachment storage key '{}' appears twice.",
                attachment.storage_key
            )));
        }
    }
    Ok(())
}

fn as_import_error(error: CoreError) -> CoreError {
    CoreError::import(error.to_string())
}

#[cfg(test)]
mod tests {
    use crate::attachments::AttachmentCopies;
    use crate::model::{Priority, TaskStatus};
    use crate::store::{IN_MEMORY, ProjectStore};

    use super::*;

    fn lane(store: &ProjectStore, project_id: &str, status: TaskStatus) -> Lane {
        store.lanes(project_id.into()).unwrap().into_iter().find(|lane| lane.status == status).unwrap()
    }

    #[test]
    fn a_file_with_a_parent_loop_or_without_parents_imports_cleanly() {
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let project = store.create_project("Website".into()).unwrap();
        let todo = lane(&store, &project.id, TaskStatus::Todo);
        let one = store.create_task(todo.id.clone(), "One".into(), false).unwrap();
        let two = store.create_task_with_parent(todo.id, "Two".into(), false, Some(one.id.clone())).unwrap();
        let parents = |store: &ProjectStore| {
            let mut tasks = store.tasks(project.id.clone()).unwrap();
            tasks.sort_by(|x, y| x.title.cmp(&y.title));
            tasks.into_iter().map(|task| task.parent_id).collect::<Vec<_>>()
        };
        let mut file: serde_json::Value = serde_json::from_str(&store.export_json().unwrap()).unwrap();

        // Made before parents: merging it keeps the ones the store has.
        for version in [14, 15] {
            let mut old = file.clone();
            old["version"] = version.into();
            old["tasks"].as_array_mut().unwrap().iter_mut().for_each(|task| {
                task.as_object_mut().unwrap().remove("parent_id");
            });
            store.import_json(old.to_string(), ImportMode::Merge).unwrap();
            assert_eq!(parents(&store), [None, Some(one.id.clone())], "version {version}");
        }

        // A loop in the file loses one parent, and both items can still be edited.
        for task in file["tasks"].as_array_mut().unwrap() {
            let other = if task["id"] == one.id.as_str() { &two.id } else { &one.id };
            task["parent_id"] = other.as_str().into();
        }
        for mode in [ImportMode::Merge, ImportMode::Replace] {
            store.import_json(file.to_string(), mode).unwrap();
            assert_eq!(parents(&store).iter().flatten().count(), 1);
            for task in store.tasks(project.id.clone()).unwrap() {
                store.update_task(TaskItem { notes: "Fine".into(), ..task }).unwrap();
            }
        }

        // A file that cleared a parent clears it here.
        for task in file["tasks"].as_array_mut().unwrap() {
            task["parent_id"] = serde_json::Value::Null;
        }
        store.import_json(file.to_string(), ImportMode::Merge).unwrap();
        assert_eq!(parents(&store), [None, None]);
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
    fn logged_time_survives_export_and_import() {
        let source = seeded_store();
        let website = source.projects(false).unwrap().remove(0);
        let task = source.tasks(website.id).unwrap().remove(0);
        source.log_time(task.id.clone(), 1800, "Hero".into()).unwrap();
        source.log_time(task.id.clone(), 90, String::new()).unwrap();
        let json = source.export_json().unwrap();
        assert!(json.contains("\"time_entries\""));

        let target = ProjectStore::open(IN_MEMORY.into()).unwrap();
        target.import_json(json.clone(), ImportMode::Replace).unwrap();
        let mut before = source.time_entries(task.id.clone()).unwrap();
        let mut after = target.time_entries(task.id.clone()).unwrap();
        before.sort_by(|a, b| a.id.cmp(&b.id));
        after.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(after, before);

        // Importing the same file again in merge mode doesn't double the time.
        target.import_json(json.clone(), ImportMode::Merge).unwrap();
        assert_eq!(target.time_entries(task.id.clone()).unwrap().len(), 2);

        // A running timer isn't exported, and a file can't start one or run a stopped one again.
        source.start_timer(task.id.clone(), String::new()).unwrap();
        let mut file: serde_json::Value = serde_json::from_str(&source.export_json().unwrap()).unwrap();
        assert_eq!(file["time_entries"].as_array().unwrap().len(), 2);
        for entry in file["time_entries"].as_array_mut().unwrap() {
            entry["ended_at"] = serde_json::Value::Null;
        }
        target.import_json(file.to_string(), ImportMode::Merge).unwrap();
        assert!(target.time_entries(task.id.clone()).unwrap().iter().all(|entry| entry.ended_at.is_some()));

        // A file that finishes the task stops the timer running on it here.
        target.start_timer(task.id.clone(), String::new()).unwrap();
        let done = lane(&target, &task.project_id, TaskStatus::Done);
        let entry = file["tasks"].as_array_mut().unwrap().iter_mut().find(|item| item["id"] == *task.id).unwrap();
        (entry["lane_id"], entry["status"]) = (done.id.into(), "done".into());
        target.import_json(file.to_string(), ImportMode::Merge).unwrap();
        assert_eq!(target.time_entries(task.id.clone()).unwrap().len(), 3);
        assert!(target.time_entries(task.id).unwrap().iter().all(|entry| entry.ended_at.is_some()));
    }

    #[test]
    fn replace_import_emits_delete_for_time_entry_whose_task_is_missing() {
        let source = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let project = source.create_project("Web".into()).unwrap();
        let todo = lane(&source, &project.id, TaskStatus::Todo);
        let kept_task = source.create_task(todo.id.clone(), "Keep".into(), false).unwrap();
        let gone_task = source.create_task(todo.id, "Drop".into(), false).unwrap();
        let entry = source.log_time(kept_task.id.clone(), 300, "Logged".into()).unwrap();

        let peer = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let peer_id = peer.device().unwrap();
        let initial = source.changes_for(0, 100_000, &peer_id, "").unwrap();
        let before_seq = initial.last().and_then(|line| line["seq"].as_i64()).unwrap_or(0);
        peer.apply_changes(&initial).unwrap();
        assert_eq!(peer.time_entries(kept_task.id.clone()).unwrap().len(), 1);

        // Replace import keeps the project and entry ID, but points the entry at a task absent from the file.
        let mut file: serde_json::Value = serde_json::from_str(&source.export_json().unwrap()).unwrap();
        file["tasks"].as_array_mut().unwrap().retain(|t| t["id"] != *gone_task.id);
        file["time_entries"][0]["task_id"] = serde_json::Value::String(gone_task.id);

        source.import_json(file.to_string(), ImportMode::Replace).unwrap();
        assert!(source.time_entries(kept_task.id.clone()).unwrap().is_empty());

        let delta = source.changes_for(before_seq, 100_000, &peer_id, "").unwrap();
        assert!(
            delta
                .iter()
                .any(|line| line["entity"] == "time" && line["entity_id"] == entry.id && line["op"] == "delete"),
            "expected delete line for dropped entry in change feed: {delta:?}"
        );
        peer.apply_changes(&delta).unwrap();
        assert!(peer.time_entries(kept_task.id).unwrap().is_empty());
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
        let japanese = store.projects(false).unwrap().into_iter().find(|p| p.key == "JP").unwrap();
        let items = store.tasks(japanese.id).unwrap();
        let mock_test = items.iter().find(|t| t.number == 5).unwrap();
        let mut steps: Vec<_> =
            items.iter().filter(|t| t.parent_id.as_ref() == Some(&mock_test.id)).map(|t| t.number).collect();
        steps.sort();
        assert_eq!(steps, [3, 4, 7]);
        let logged = |number: i64| -> i64 {
            let task = tasks.iter().find(|t| t.number == number).unwrap();
            store.time_entries(task.id.clone()).unwrap().iter().map(|entry| entry.seconds).sum()
        };
        assert_eq!([logged(18), logged(12), logged(1)], [5400, 6300, 0]);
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

    #[test]
    fn attachments_metadata_round_trips_validates_and_keeps_disk_files_on_replace() {
        let root = std::env::temp_dir().join(format!("openboard-attach-transfer-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let sample = root.join("spec.pdf");
        std::fs::write(&sample, b"%PDF-1.4").unwrap();

        let source = ProjectStore::open(root.join("src.sqlite").to_string_lossy().into_owned()).unwrap();
        let p = source.create_project("Docs".into()).unwrap();
        let t = source.create_task(lane(&source, &p.id, TaskStatus::Todo).id, "Read spec".into(), false).unwrap();
        let att = source.add_attachment(t.id.clone(), sample.to_string_lossy().into_owned(), None).unwrap();
        let exported = source.export_json().unwrap();
        assert!(exported.contains(&format!("\"version\": {VERSION}")));

        let target_dir = root.join("target");
        std::fs::create_dir_all(&target_dir).unwrap();
        let target = ProjectStore::open(target_dir.join("dst.sqlite").to_string_lossy().into_owned()).unwrap();
        let tp = target.create_project("Old".into()).unwrap();
        let tt = target.create_task(lane(&target, &tp.id, TaskStatus::Todo).id, "Old task".into(), false).unwrap();
        let old_att = target.add_attachment(tt.id.clone(), sample.to_string_lossy().into_owned(), None).unwrap();
        let old_path = std::path::PathBuf::from(target.attachment_path(old_att.id.clone()).unwrap());
        assert!(old_path.exists());

        // Replace clears old metadata rows without deleting disk files, and loads imported metadata.
        target.import_json(exported.clone(), ImportMode::Replace).unwrap();
        assert!(old_path.exists());
        assert!(target.attachments(tt.id).unwrap().is_empty());
        assert_eq!(target.attachments(t.id.clone()).unwrap(), vec![att.clone()]);

        // Merge drops orphan rows and storage_key clashes, and fills blank mime_type.
        let mut parsed: serde_json::Value = serde_json::from_str(&exported).unwrap();
        let clash_key = att.storage_key.clone();
        let orphan_key = format!("{}.txt", uuid::Uuid::new_v4().simple());
        let blank_mime_key = format!("{}.csv", uuid::Uuid::new_v4().simple());
        parsed["attachments"] = serde_json::json!([
            {
                "id": "att-clash",
                "task_id": t.id,
                "filename": "clash.pdf",
                "storage_key": clash_key,
                "mime_type": "application/pdf",
                "size_bytes": 8,
                "created_at": 1
            },
            {
                "id": "att-orphan",
                "task_id": "missing-task",
                "filename": "orphan.txt",
                "storage_key": orphan_key,
                "mime_type": "text/plain",
                "size_bytes": 3,
                "created_at": 2
            },
            {
                "id": "att-blank-mime",
                "task_id": t.id,
                "filename": "report.csv",
                "storage_key": blank_mime_key,
                "mime_type": "",
                "size_bytes": 10,
                "created_at": att.created_at + 1
            }
        ]);
        target.import_json(parsed.to_string(), ImportMode::Merge).unwrap();
        let after_merge = target.attachments(t.id.clone()).unwrap();
        assert_eq!(after_merge.len(), 2);
        assert_eq!(after_merge[0].id, att.id);
        assert_eq!(after_merge[1].id, "att-blank-mime");
        assert_eq!(after_merge[1].mime_type, "text/csv");

        // Invalid attachment entries are rejected without mutating the store.
        let bad_cases = [
            serde_json::json!([{
                "id": "bad-key", "task_id": t.id, "filename": "x.pdf",
                "storage_key": "../escape.pdf", "mime_type": "application/pdf", "size_bytes": 1, "created_at": 1
            }]),
            serde_json::json!([{
                "id": "bad-size", "task_id": t.id, "filename": "x.pdf",
                "storage_key": format!("{}.pdf", uuid::Uuid::new_v4().simple()),
                "mime_type": "application/pdf", "size_bytes": MAX_ATTACHMENT_BYTES + 1, "created_at": 1
            }]),
            serde_json::json!([{
                "id": "neg-size", "task_id": t.id, "filename": "x.pdf",
                "storage_key": format!("{}.pdf", uuid::Uuid::new_v4().simple()),
                "mime_type": "application/pdf", "size_bytes": -1, "created_at": 1
            }]),
            serde_json::json!([{
                "id": "bad-name", "task_id": t.id, "filename": "a/b.pdf",
                "storage_key": format!("{}.pdf", uuid::Uuid::new_v4().simple()),
                "mime_type": "application/pdf", "size_bytes": 1, "created_at": 1
            }]),
            serde_json::json!([
                {
                    "id": "dup-id", "task_id": t.id, "filename": "a.pdf",
                    "storage_key": format!("{}.pdf", uuid::Uuid::new_v4().simple()),
                    "mime_type": "application/pdf", "size_bytes": 1, "created_at": 1
                },
                {
                    "id": "dup-id", "task_id": t.id, "filename": "b.pdf",
                    "storage_key": format!("{}.pdf", uuid::Uuid::new_v4().simple()),
                    "mime_type": "application/pdf", "size_bytes": 1, "created_at": 2
                }
            ]),
            serde_json::json!([
                {
                    "id": "k1", "task_id": t.id, "filename": "a.pdf",
                    "storage_key": "0123456789abcdef0123456789abcdef.pdf",
                    "mime_type": "application/pdf", "size_bytes": 1, "created_at": 1
                },
                {
                    "id": "k2", "task_id": t.id, "filename": "b.pdf",
                    "storage_key": "0123456789abcdef0123456789abcdef.pdf",
                    "mime_type": "application/pdf", "size_bytes": 1, "created_at": 2
                }
            ]),
        ];
        for bad in bad_cases {
            let mut doc: serde_json::Value = serde_json::from_str(&exported).unwrap();
            doc["attachments"] = bad;
            assert!(matches!(target.import_json(doc.to_string(), ImportMode::Replace), Err(CoreError::Import { .. })));
        }
        assert_eq!(target.attachments(t.id).unwrap().len(), 2);

        drop(source);
        drop(target);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bundle_export_and_import_round_trip_files_and_handle_missing_and_clashes() {
        let root = std::env::temp_dir().join(format!("openboard-bundle-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let file_a = root.join("design.pdf");
        let file_b = root.join("notes.txt");
        fs::write(&file_a, b"%PDF-bundle-a").unwrap();
        fs::write(&file_b, b"bundle-b-text").unwrap();

        let source = ProjectStore::open(root.join("src/OpenBoard.sqlite").to_string_lossy().into_owned()).unwrap();
        let p1 = source.create_project("Alpha".into()).unwrap();
        let p2 = source.create_project("Beta".into()).unwrap();
        let t1 = source.create_task(lane(&source, &p1.id, TaskStatus::Todo).id, "T1".into(), false).unwrap();
        let t2 = source.create_task(lane(&source, &p2.id, TaskStatus::Todo).id, "T2".into(), false).unwrap();
        let a1 = source.add_attachment(t1.id.clone(), file_a.to_string_lossy().into_owned(), None).unwrap();
        let a_missing = source.add_attachment(t1.id.clone(), file_b.to_string_lossy().into_owned(), None).unwrap();
        let a2 = source.add_attachment(t2.id.clone(), file_b.to_string_lossy().into_owned(), None).unwrap();
        // Simulate one attachment whose file went missing on disk.
        let missing_src = PathBuf::from(source.attachment_path(a_missing.id.clone()).unwrap());
        fs::remove_file(&missing_src).unwrap();

        // Full bundle export reports copied vs missing accurately and keeps daily JSON free of bytes.
        let full_bundle = root.join("full-bundle");
        let exported = source.export_bundle(full_bundle.to_string_lossy().into_owned()).unwrap();
        assert_eq!(exported, BundleSummary { projects: 2, tasks: 2, attachments_copied: 2, attachments_missing: 1 });
        assert!(full_bundle.join("data.json").is_file());
        assert!(full_bundle.join("attachments").join(&a1.storage_key).is_file());
        assert!(full_bundle.join("attachments").join(&a2.storage_key).is_file());
        // Refuses to overwrite an existing destination.
        assert!(matches!(
            source.export_bundle(full_bundle.to_string_lossy().into_owned()),
            Err(CoreError::InvalidInput { .. })
        ));

        // Project bundle includes only p1's attachments.
        let project_bundle = root.join("alpha-bundle");
        let p_exported =
            source.export_project_bundle(p1.id.clone(), project_bundle.to_string_lossy().into_owned()).unwrap();
        assert_eq!(p_exported, BundleSummary { projects: 1, tasks: 1, attachments_copied: 1, attachments_missing: 1 });
        assert!(project_bundle.join("attachments").join(&a1.storage_key).is_file());
        assert!(!project_bundle.join("attachments").join(&a2.storage_key).exists());

        // In-memory store rejects import_bundle.
        let memory = ProjectStore::open(IN_MEMORY.into()).unwrap();
        assert!(matches!(
            memory.import_bundle(full_bundle.to_string_lossy().into_owned(), ImportMode::Replace),
            Err(CoreError::InvalidInput { .. })
        ));

        // Replace import copies files into target/attachments and reports missing honestly.
        let target = ProjectStore::open(root.join("dst/OpenBoard.sqlite").to_string_lossy().into_owned()).unwrap();
        let imported = target.import_bundle(full_bundle.to_string_lossy().into_owned(), ImportMode::Replace).unwrap();
        assert_eq!(imported, BundleSummary { projects: 2, tasks: 2, attachments_copied: 2, attachments_missing: 1 });
        assert_eq!(fs::read(target.attachment_path(a1.id.clone()).unwrap()).unwrap(), b"%PDF-bundle-a");
        assert_eq!(fs::read(target.attachment_path(a2.id.clone()).unwrap()).unwrap(), b"bundle-b-text");
        assert!(!Path::new(&target.attachment_path(a_missing.id).unwrap()).exists());

        // Re-importing in Merge mode keeps existing files without duplicating copies or marking missing.
        let reimported = target.import_bundle(full_bundle.to_string_lossy().into_owned(), ImportMode::Merge).unwrap();
        assert_eq!(reimported, BundleSummary { projects: 2, tasks: 2, attachments_copied: 0, attachments_missing: 1 });

        // Merge skips copying orphan attachments and storage_key clashes.
        let clash_bundle = root.join("clash-bundle");
        fs::create_dir_all(clash_bundle.join("attachments")).unwrap();
        let orphan_key = format!("{}.txt", uuid::Uuid::new_v4().simple());
        fs::write(clash_bundle.join("attachments").join(&orphan_key), b"orphan").unwrap();
        let mut doc: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(full_bundle.join("data.json")).unwrap()).unwrap();
        doc["attachments"] = serde_json::json!([
            {
                "id": "clash-id",
                "task_id": t1.id,
                "filename": "clash.pdf",
                "storage_key": a1.storage_key,
                "mime_type": "application/pdf",
                "size_bytes": 13,
                "created_at": 1
            },
            {
                "id": "orphan-id",
                "task_id": "missing-task",
                "filename": "orphan.txt",
                "storage_key": orphan_key,
                "mime_type": "text/plain",
                "size_bytes": 6,
                "created_at": 2
            }
        ]);
        fs::write(clash_bundle.join("data.json"), doc.to_string()).unwrap();
        let clash_summary =
            target.import_bundle(clash_bundle.to_string_lossy().into_owned(), ImportMode::Merge).unwrap();
        assert_eq!(clash_summary.attachments_copied, 0);
        assert_eq!(clash_summary.attachments_missing, 0);
        assert!(!root.join("dst/attachments").join(&orphan_key).exists());

        #[cfg(unix)]
        {
            // Symlinked data.json, attachments dir, or attachment file inside a bundle are rejected.
            let secret = root.join("secret.txt");
            fs::write(&secret, b"secret").unwrap();

            let bad_data = root.join("bad-data");
            fs::create_dir_all(&bad_data).unwrap();
            std::os::unix::fs::symlink(full_bundle.join("data.json"), bad_data.join("data.json")).unwrap();
            assert!(target.import_bundle(bad_data.to_string_lossy().into_owned(), ImportMode::Merge).is_err());

            let bad_att_dir = root.join("bad-att-dir");
            fs::create_dir_all(&bad_att_dir).unwrap();
            fs::copy(full_bundle.join("data.json"), bad_att_dir.join("data.json")).unwrap();
            std::os::unix::fs::symlink(full_bundle.join("attachments"), bad_att_dir.join("attachments")).unwrap();
            assert!(target.import_bundle(bad_att_dir.to_string_lossy().into_owned(), ImportMode::Merge).is_err());

            let rollback_dst =
                ProjectStore::open(root.join("rb/OpenBoard.sqlite").to_string_lossy().into_owned()).unwrap();
            let bad_file = root.join("bad-file");
            fs::create_dir_all(bad_file.join("attachments")).unwrap();
            fs::copy(full_bundle.join("data.json"), bad_file.join("data.json")).unwrap();
            fs::copy(
                full_bundle.join("attachments").join(&a1.storage_key),
                bad_file.join("attachments").join(&a1.storage_key),
            )
            .unwrap();
            std::os::unix::fs::symlink(&secret, bad_file.join("attachments").join(&a2.storage_key)).unwrap();
            assert!(rollback_dst.import_bundle(bad_file.to_string_lossy().into_owned(), ImportMode::Replace).is_err());
            // Newly copied file a1 must be rolled back when a2 fails validation.
            assert!(!root.join("rb/attachments").join(&a1.storage_key).exists());
            drop(rollback_dst);
        }

        drop(source);
        drop(target);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn backups_keep_attachment_files_until_no_backup_lists_them() {
        let root = std::env::temp_dir().join(format!("openboard-backup-files-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let photo = root.join("photo.png");
        fs::write(&photo, b"pixels").unwrap();
        let store = ProjectStore::open(text(&root.join("mac/OpenBoard.sqlite"))).unwrap();
        let project = store.create_project("Alpha".into()).unwrap();
        let todo = lane(&store, &project.id, TaskStatus::Todo).id;
        let task = store.create_task(todo.clone(), "Keep".into(), false).unwrap();
        let kept = store.add_attachment(task.id, text(&photo), None).unwrap();
        let doomed = store.create_task(todo, "Delete".into(), false).unwrap();
        let lost = store.add_attachment(doomed.id.clone(), text(&photo), None).unwrap();
        let counts = |copied, missing| AttachmentCopies { copied, missing };
        let backups = root.join("mac/Backups");
        let copy = |key: &str| backups.join("attachments").join(key);

        // With the setting off nothing is copied; with it on, each file is, and only once.
        assert_eq!(store.back_up_attachments(false).unwrap(), counts(0, 0));
        assert!(!backups.exists());
        fs::create_dir_all(&backups).unwrap();
        let backup = backups.join("OpenBoard 2026-01-01.json");
        fs::write(&backup, store.export_json().unwrap()).unwrap();
        assert_eq!(store.back_up_attachments(true).unwrap(), counts(2, 0));
        assert_eq!(store.back_up_attachments(true).unwrap(), counts(0, 0));
        assert_eq!(fs::read(copy(&kept.storage_key)).unwrap(), b"pixels");

        // Deleting the item deletes its file, but not the copy the backup needs.
        store.delete_task(doomed.id).unwrap();
        store.back_up_attachments(true).unwrap();
        assert!(copy(&lost.storage_key).is_file());

        // Importing the backup brings it back, here and on another computer.
        store.import_json(fs::read_to_string(&backup).unwrap(), ImportMode::Merge).unwrap();
        assert_eq!(store.restore_attachments(text(&backup)).unwrap(), counts(1, 0));
        assert_eq!(fs::read(store.attachment_path(lost.id.clone()).unwrap()).unwrap(), b"pixels");
        let other = ProjectStore::open(text(&root.join("other/OpenBoard.sqlite"))).unwrap();
        other.import_json(fs::read_to_string(&backup).unwrap(), ImportMode::Replace).unwrap();
        assert_eq!(other.restore_attachments(text(&root.join("elsewhere.json"))).unwrap(), counts(0, 2));
        assert_eq!(other.restore_attachments(text(&backup)).unwrap(), counts(2, 0));

        // A copy goes with the last backup that lists it, unless a backup can't be read.
        store.delete_task(lost.task_id).unwrap();
        fs::write(&backup, store.export_json().unwrap()).unwrap();
        let broken = backups.join("OpenBoard 2026-01-02.json");
        fs::write(&broken, "{").unwrap();
        store.back_up_attachments(true).unwrap();
        assert!(copy(&lost.storage_key).is_file());
        fs::remove_file(&broken).unwrap();
        fs::write(backups.join("attachments/notes.txt"), "mine").unwrap();
        store.back_up_attachments(false).unwrap();
        assert!(!copy(&lost.storage_key).exists());
        assert!(copy(&kept.storage_key).is_file() && copy("notes.txt").is_file());

        // A file gone from the store too is counted, and a store in memory has none.
        fs::remove_file(store.attachment_path(kept.id).unwrap()).unwrap();
        fs::remove_file(copy(&kept.storage_key)).unwrap();
        assert_eq!(store.back_up_attachments(true).unwrap(), counts(0, 1));
        let memory = ProjectStore::open(IN_MEMORY.into()).unwrap();
        assert_eq!(memory.back_up_attachments(true).unwrap(), counts(0, 0));
        assert_eq!(memory.restore_attachments(text(&backup)).unwrap(), counts(0, 0));

        drop((store, other));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn one_file_that_cannot_be_copied_does_not_stop_the_rest() {
        let root = std::env::temp_dir().join(format!("openboard-backup-error-{}", uuid::Uuid::new_v4()));
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir_all(&from).unwrap();
        let keys: Vec<String> = (0..2).map(|_| uuid::Uuid::new_v4().simple().to_string()).collect();
        // Over the size limit, without writing that much.
        File::create(from.join(&keys[0])).unwrap().set_len(crate::model::MAX_ATTACHMENT_BYTES as u64 + 1).unwrap();
        fs::write(from.join(&keys[1]), b"fine").unwrap();
        assert!(attachments::copy_missing(&keys, &[from], &to).is_err());
        assert!(!to.join(&keys[0]).exists());
        assert_eq!(fs::read(to.join(&keys[1])).unwrap(), b"fine");
        assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
        fs::remove_dir_all(&root).unwrap();
    }
}
