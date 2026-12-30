//! The C ABI the Windows app (C#, `windows/src/OpenBoard.Core/Native.cs`) uses to reach the store.
//!
//! The Swift app goes through UniFFI. C# has no UniFFI generator that keeps up with it, so this is a
//! small, fixed C surface instead, with JSON as the wire format: every model already serializes with
//! serde, so a new store method needs one line in [`dispatch`] and nothing else changes shape.
//!
//! Safety rules, kept by every function here:
//! - No panic crosses the boundary: each entry point runs inside `catch_unwind` and reports a panic
//!   as an error value.
//! - Null pointers and strings that aren't UTF-8 are errors, never undefined behavior.
//! - Strings returned to the caller are owned by Rust and must go back through [`ob_string_free`];
//!   a store handle from [`ob_store_open`] goes back through [`ob_store_close`], once.
//!
//! A call answers `{"ok": <value>}` or `{"error": {"kind": "...", "message": "..."}}`. Kinds are
//! `storage`, `not_found`, `invalid_input`, `import` (the [`CoreError`] cases), and `bad_call` for a
//! method or argument the bridge doesn't know.

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::connector::app::ConnectorHub;
use crate::error::CoreError;
use crate::model::{
    AgentSession, Cycle, LinkKind, Module, NewProject, PinKind, Project, TaskItem, TaskLabel, TaskStatus,
};
use crate::store::ProjectStore;
use crate::transfer::ImportMode;

/// Bumped when a function here changes signature or a call changes meaning.
pub const ABI_VERSION: u32 = 1;

/// An open store, as the caller holds it.
pub struct StoreHandle {
    hub: Arc<ConnectorHub>,
    store: Arc<ProjectStore>,
}

#[unsafe(no_mangle)]
pub extern "C" fn ob_abi_version() -> u32 {
    ABI_VERSION
}

/// Opens or creates the store at `path`. Returns null and sets `*error` (when `error` isn't null) to
/// an owned message on failure.
///
/// # Safety
/// `path` must be null or a NUL-terminated string; `error` must be null or point to writable memory
/// for one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ob_store_open(path: *const c_char, error: *mut *mut c_char) -> *mut StoreHandle {
    let opened = catch_unwind(|| {
        // SAFETY: the caller passes null or a NUL-terminated string.
        let path = unsafe { text(path) }.map_err(|message| CoreError::InvalidInput { message })?;
        ProjectStore::open(path.clone()).map(|store| StoreHandle { hub: ConnectorHub::new(store.clone(), path), store })
    });
    let failure = match opened {
        Ok(Ok(store)) => return Box::into_raw(Box::new(store)),
        Ok(Err(error)) => error.to_string(),
        Err(_) => "The store panicked while opening.".to_string(),
    };
    if !error.is_null() {
        // SAFETY: the caller passes null or a pointer to writable memory for one pointer.
        unsafe { *error = owned(failure) };
    }
    std::ptr::null_mut()
}

/// Closes a store from [`ob_store_open`]. Null is ignored.
///
/// # Safety
/// `handle` must be null or a handle from [`ob_store_open`] that hasn't been closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ob_store_close(handle: *mut StoreHandle) {
    if !handle.is_null() {
        // SAFETY: the handle came from `Box::into_raw` in `ob_store_open` and is closed once.
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(handle) })));
    }
}

/// Runs one store method with JSON arguments (an object, or null for none) and returns the JSON
/// answer described in the module docs. Never returns null.
///
/// # Safety
/// `handle` must be null or a live handle from [`ob_store_open`]; `method` and `arguments` must be
/// null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ob_store_call(
    handle: *const StoreHandle,
    method: *const c_char,
    arguments: *const c_char,
) -> *mut c_char {
    let answer = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return bad_call("The store is not open.");
        }
        // SAFETY: a non-null handle is live, per the contract above.
        let handle = unsafe { &*handle };
        // SAFETY: the caller passes null or NUL-terminated strings.
        let (method, arguments) = match unsafe { (text(method), optional_text(arguments)) } {
            (Ok(method), Ok(arguments)) => (method, arguments),
            (Err(message), _) | (_, Err(message)) => return bad_call(&message),
        };
        let arguments = match arguments.map(|raw| serde_json::from_str::<Value>(&raw)).transpose() {
            Ok(value) => value.unwrap_or(Value::Null),
            Err(error) => return bad_call(&format!("The arguments are not JSON: {error}")),
        };
        if let Some(op) = method.strip_prefix("hub_") {
            answer(hub_call(&handle.hub, op, &arguments))
        } else {
            call(&handle.store, &method, &arguments)
        }
    }))
    .unwrap_or_else(|_| json!({ "error": { "kind": "panic", "message": "The store panicked." } }));
    owned(answer.to_string())
}

/// Thin CLI entry point exported for `openboard-thin.exe` so the Windows bundle shares one
/// copy of `openboard_core.dll` and SQLite between the desktop app and `bin/openboard.exe`.
#[unsafe(no_mangle)]
pub extern "C" fn ob_cli_run() -> i32 {
    catch_unwind(|| crate::cli::run(std::env::args().skip(1).collect())).unwrap_or(1)
}

/// Frees a string this library returned. Null is ignored.
///
/// # Safety
/// `value` must be null or a string from this library that hasn't been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ob_string_free(value: *mut c_char) {
    if !value.is_null() {
        // SAFETY: the string came from `CString::into_raw` in `owned` and is freed once.
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { CString::from_raw(value) })));
    }
}

/// The store the app and the `openboard` command use when no other is given, for this platform.
#[unsafe(no_mangle)]
pub extern "C" fn ob_default_store_path() -> *mut c_char {
    owned(crate::cli::default_store_path().to_string_lossy().into_owned())
}

/// The agent guide (`openboard help`), for the app's Help menu.
#[unsafe(no_mangle)]
pub extern "C" fn ob_guide() -> *mut c_char {
    owned(crate::agent::guide().to_string())
}

/// Runs `method` on `store`: the same answer [`ob_store_call`] returns, as a value.
pub fn call(store: &Arc<ProjectStore>, method: &str, arguments: &Value) -> Value {
    answer(dispatch(store, method, arguments))
}

/// Runs `op` (a method without its `hub_`) on the connector hub the Mac app uses through UniFFI.
fn hub_call(h: &ConnectorHub, op: &str, args: &Value) -> Result<Result<Value, CoreError>, String> {
    let a = Args(args);
    let id = || a.get("id");
    Ok(match op {
        "start" => Ok(json!(h.start())),
        "stop" => {
            h.stop();
            Ok(json!(true))
        }
        "generation" => Ok(json!(h.generation())),
        "list" => to_json(h.list()),
        "get" => to_json(h.get(id()?)),
        "project" => to_json(h.project(id()?, a.get("project_id")?)),
        "inspect" => to_json(h.inspect(a.get("folder")?)),
        "add" => to_json(h.add(a.get("folder")?)),
        "reset" => to_json(h.reset(id()?)),
        "remove" => to_json(h.remove(id()?)),
        "set" => {
            h.set_value(id()?, a.get("key")?, a.optional("value_json")?, a.optional("project_id")?).map(|_| json!(true))
        }
        "enable" => h.set_enabled(id()?, a.get("enabled")?, a.optional("project_id")?).map(|_| json!(true)),
        "every" => h.set_every(id()?, a.optional("every")?).map(|_| json!(true)),
        "run" => h.run_now(id()?).map(|_| json!(true)),
        "cancel" => {
            h.stop_run(id()?);
            Ok(json!(true))
        }
        "check" => to_json(h.check(id()?)),
        "options" => to_json(h.options(id()?, a.get("name")?)),
        "action" => to_json(h.run_action(id()?, a.get("action")?, a.optional("input")?)),
        "log" => to_json(h.log(id()?)),
        _ => return Err(format!("Unknown connector operation '{op}'.")),
    })
}

fn answer(result: Result<Result<Value, CoreError>, String>) -> Value {
    match result {
        Ok(Ok(value)) => json!({ "ok": value }),
        Ok(Err(error)) => {
            let kind = match &error {
                CoreError::Storage { .. } => "storage",
                CoreError::NotFound { .. } => "not_found",
                CoreError::InvalidInput { .. } => "invalid_input",
                CoreError::Import { .. } => "import",
            };
            json!({ "error": { "kind": kind, "message": error.to_string() } })
        }
        Err(message) => bad_call(&message),
    }
}

/// The outer `Result` is a bad call (unknown method, missing or malformed argument); the inner one is
/// the store's own answer.
fn dispatch(store: &ProjectStore, method: &str, args: &Value) -> Result<Result<Value, CoreError>, String> {
    let a = Args(args);
    Ok(match method {
        "project_repository" => to_json(store.project_repository(a.get("project_id")?).map(Option::unwrap_or_default)),
        "set_project_repository" => to_json(store.set_project_repository(a.get("project_id")?, a.get("path")?)),
        "commit_details" => to_json(store.commit_details(a.get("project_id")?, a.get("id")?)),
        "update_task_preserving_commit" => to_json(store.update_task_fields(a.get("task")?, false)),
        "set_task_commit" => {
            let base: TaskItem = a.get("task")?;
            let mut edited = base.clone();
            edited.commit_id = a.get("commit_id")?;
            if edited.commit_id != base.commit_id {
                edited.commit_date = None;
            }
            to_json(store.update_task_from(base, edited))
        }
        "projects" => to_json(store.projects(a.get("include_archived")?)),
        "create_project" => to_json(store.create_project(a.get("name")?)),
        "create_project_from" => to_json(store.create_project_from(a.get::<NewProject>("draft")?)),
        // A key being typed, before there is a project to save it on.
        "check_project_key" => to_json(crate::model::normalized_key(&a.get::<String>("key")?)),
        "suggest_project_key" => to_json(store.suggest_project_key(a.get("name")?)),
        "rename_project" => to_json(store.rename_project(a.get("id")?, a.get("name")?)),
        "update_project" => to_json(store.update_project(a.get::<Project>("project")?)),
        "save_project_labels" => {
            to_json(store.save_project_labels(a.get("project")?, a.get("edits")?, a.get("deleted")?))
        }
        "save_project_settings" => to_json(store.save_project_settings(
            a.get::<Project>("project")?,
            a.get::<Vec<TaskLabel>>("labels")?,
            a.get("new_label_name")?,
            a.get("new_label_color")?,
            a.get("repository")?,
        )),
        "move_project" => to_json(store.move_project(a.get("id")?, a.get("index")?)),
        "set_project_archived" => to_json(store.set_project_archived(a.get("id")?, a.get("archived")?)),
        "delete_project" => to_json(store.delete_project(a.get("id")?)),

        "labels" => to_json(store.labels(a.get("project_id")?)),
        "create_label" => to_json(store.create_label(a.get("project_id")?, a.get("name")?, a.get("color")?)),
        "update_label" => to_json(store.update_label(a.get::<TaskLabel>("label")?)),
        "delete_label" => to_json(store.delete_label(a.get("id")?)),
        "set_task_labels" => to_json(store.set_task_labels(a.get("task_id")?, a.get("label_ids")?)),

        "lanes" => to_json(store.lanes(a.get("project_id")?)),
        "create_lane" => {
            to_json(store.create_lane(a.get("project_id")?, a.get("name")?, a.get::<TaskStatus>("status")?))
        }
        "rename_lane" => to_json(store.rename_lane(a.get("id")?, a.get("name")?)),
        "set_lane_status" => to_json(store.set_lane_status(a.get("id")?, a.get::<TaskStatus>("status")?)),
        "move_lane" => to_json(store.move_lane(a.get("id")?, a.get("index")?)),
        "delete_lane" => to_json(store.delete_lane(a.get("id")?, a.get("move_tasks_to")?)),

        "tasks" => to_json(store.tasks(a.get("project_id")?)),
        "create_task" => to_json(store.create_task_with_parent(
            a.get("lane_id")?,
            a.get("title")?,
            a.get("at_top")?,
            a.optional("parent_id")?,
        )),
        "update_task" => {
            // Older clients (including the Windows UI) do not serialize commit fields.
            // Omission preserves the stored reference; explicit null still unlinks it.
            let update_commit = args.get("task").and_then(|task| task.get("commit_id")).is_some();
            to_json(store.update_task_fields(a.get::<TaskItem>("task")?, update_commit))
        }
        "update_task_from" => to_json(store.update_task_from(a.get::<TaskItem>("base")?, a.get::<TaskItem>("task")?)),
        "move_task" => to_json(store.move_task(a.get("id")?, a.get("lane_id")?, a.get("index")?)),
        "set_task_status" => to_json(store.set_task_status(a.get("id")?, a.get::<TaskStatus>("status")?)),
        "delete_task" => to_json(store.delete_task(a.get("id")?)),
        "archive_task" => to_json(store.archive_task(a.get("id")?)),
        "restore_task" => to_json(store.restore_task(a.get("id")?)),
        "claim_task" => to_json(store.claim_task(
            a.get("id")?,
            a.get("agent")?,
            a.optional("claim")?,
            a.optional("force")?.unwrap_or(false),
        )),
        "release_task" => to_json(store.release_task(a.get("id")?, a.optional("agent")?, a.optional("claim")?)),
        "set_agent_session" => to_json(store.set_agent_session(
            a.get("id")?,
            a.get::<AgentSession>("session")?,
            a.optional("agent")?,
            a.optional("claim")?,
        )),
        "archived_tasks" => to_json(store.archived_tasks(a.get("project_id")?)),
        "task_history" => to_json(store.task_history(a.get("task_id")?)),
        "restore_change" => to_json(store.restore_change(a.get("change")?)),
        "subtasks" => to_json(store.subtasks(a.get("task_id")?)),

        "item_links" => to_json(store.item_links(a.get("task_id")?)),
        "create_item_link" => to_json(store.create_item_link(
            a.get("source_item")?,
            a.get::<LinkKind>("kind")?,
            a.get("target_item")?,
            a.get("target_ref")?,
        )),
        "delete_item_link" => to_json(store.delete_item_link(a.get("id")?)),
        "blocked_task_ids" => to_json(store.blocked_task_ids(a.get("project_id")?)),
        "attachments" => to_json(store.attachments(a.get("task_id")?)),
        "add_attachment" => {
            to_json(store.add_attachment(a.get("task_id")?, a.get("source_path")?, a.optional("filename")?))
        }
        "remove_attachment" => to_json(store.remove_attachment(a.get("id")?)),
        "attachment_path" => to_json(store.attachment_path(a.get("id")?)),
        "outside_links" => to_json(store.outside_links(a.get("task_id")?, a.get("connector")?)),
        "outside_link" => to_json(store.outside_link(a.get("connector")?, a.get("outside_id")?)),
        "connect_task" => to_json(store.connect_task(
            a.get("task_id")?,
            a.get("connector")?,
            a.get("outside_id")?,
            a.optional::<String>("url")?.unwrap_or_default(),
        )),
        "set_outside_state" => {
            to_json(store.set_outside_state(a.get("task_id")?, a.get("connector")?, a.get("agreed")?))
        }
        "disconnect_task" => to_json(store.disconnect_task(a.get("task_id")?, a.get("connector")?)),
        "connector_state" => to_json(store.connector_state(a.get("connector")?)),
        "set_connector_state" => to_json(store.set_connector_state(
            a.get("connector")?,
            a.optional("set")?.unwrap_or_default(),
            a.optional("unset")?.unwrap_or_default(),
            a.optional("clear")?.unwrap_or_default(),
        )),

        "search" => to_json(store.search(a.get("query")?, a.get("limit")?)),
        "search_tasks" => to_json(store.search_tasks(a.get("query")?, a.get("limit")?)),

        "cycles" => to_json(store.cycles(a.get("project_id")?)),
        "create_cycle" => {
            to_json(store.create_cycle(a.get("project_id")?, a.get("name")?, a.get("start_date")?, a.get("end_date")?))
        }
        "update_cycle" => to_json(store.update_cycle(a.get::<Cycle>("cycle")?)),
        "delete_cycle" => to_json(store.delete_cycle(a.get("id")?)),

        "modules" => to_json(store.modules(a.get("project_id")?)),
        "create_module" => to_json(store.create_module(a.get("project_id")?, a.get("name")?, a.get("description")?)),
        "update_module" => to_json(store.update_module(a.get::<Module>("module")?)),
        "set_module_archived" => to_json(store.set_module_archived(a.get("id")?, a.get("archived")?)),
        "delete_module" => to_json(store.delete_module(a.get("id")?)),

        "pins" => to_json(store.pins(a.get("project_id")?)),
        "pin_item" => to_json(store.pin_item(a.get::<PinKind>("kind")?, a.get("item_id")?)),
        "unpin_item" => to_json(store.unpin_item(a.get::<PinKind>("kind")?, a.get("item_id")?)),
        "move_pin" => to_json(store.move_pin(a.get("id")?, a.get("index")?)),

        "data_version" => to_json(store.data_version()),
        "export_json" => to_json(store.export_json()),
        "export_project_json" => to_json(store.export_project_json(a.get("project_id")?)),
        "import_json" => to_json(store.import_json(a.get("json")?, a.get::<ImportMode>("mode")?)),
        "back_up_attachments" => to_json(store.back_up_attachments(a.get("copying")?)),
        "restore_attachments" => to_json(store.restore_attachments(a.get("imported_file")?)),
        "export_bundle" => to_json(store.export_bundle(a.get("destination")?)),
        "export_project_bundle" => to_json(store.export_project_bundle(a.get("project_id")?, a.get("destination")?)),
        "import_bundle" => to_json(store.import_bundle(a.get("source")?, a.get::<ImportMode>("mode")?)),
        "import_external" => to_json(store.import_external(a.get("project_id")?, a.get("content")?)),
        "start_timer" => to_json(store.start_timer(a.get("task_id")?, a.get("note")?)),
        "stop_timer" => to_json(store.stop_timer(a.get("task_id")?)),
        "log_time" => to_json(store.log_time(a.get("task_id")?, a.get("seconds")?, a.get("note")?)),
        "time_entries" => to_json(store.time_entries(a.get("task_id")?)),
        "delete_time_entry" => to_json(store.delete_time_entry(a.get("id")?)),
        _ => return Err(format!("Unknown store method '{method}'.")),
    })
}

struct Args<'a>(&'a Value);

impl Args<'_> {
    fn get<T: DeserializeOwned>(&self, name: &str) -> Result<T, String> {
        let value = self.0.get(name).ok_or_else(|| format!("Missing argument '{name}'."))?;
        serde_json::from_value(value.clone()).map_err(|error| format!("Argument '{name}': {error}"))
    }

    /// An argument that may be left out or null.
    fn optional<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, String> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(_) => self.get(name).map(Some),
        }
    }
}

fn to_json<T: serde::Serialize>(result: Result<T, CoreError>) -> Result<Value, CoreError> {
    result.and_then(|value| {
        serde_json::to_value(value).map_err(|error| CoreError::Storage { message: error.to_string() })
    })
}

fn bad_call(message: &str) -> Value {
    json!({ "error": { "kind": "bad_call", "message": message } })
}

/// A C string handed to the caller; NUL bytes inside (impossible in JSON, possible in a path) are dropped.
fn owned(value: String) -> *mut c_char {
    let value = CString::new(value).unwrap_or_else(|error| {
        let mut bytes = error.into_vec();
        bytes.retain(|byte| *byte != 0);
        CString::new(bytes).unwrap_or_default()
    });
    value.into_raw()
}

/// # Safety
/// `value` must be null or a NUL-terminated string.
unsafe fn text(value: *const c_char) -> Result<String, String> {
    // SAFETY: forwarded from the caller.
    unsafe { optional_text(value) }?.ok_or_else(|| "A required string was null.".to_string())
}

/// # Safety
/// `value` must be null or a NUL-terminated string.
unsafe fn optional_text(value: *const c_char) -> Result<Option<String>, String> {
    if value.is_null() {
        return Ok(None);
    }
    // SAFETY: the caller passes a NUL-terminated string.
    let value = unsafe { CStr::from_ptr(value) };
    value.to_str().map(|text| Some(text.to_string())).map_err(|_| "A string was not UTF-8.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::IN_MEMORY;

    fn store() -> Arc<ProjectStore> {
        ProjectStore::open(IN_MEMORY.to_string()).unwrap()
    }

    fn ok(answer: Value) -> Value {
        assert!(answer.get("error").is_none(), "unexpected error: {answer}");
        answer["ok"].clone()
    }

    #[test]
    fn windows_commit_links_resolve_and_preserve_concurrent_edits() {
        let store = ProjectStore::open(":memory:".into()).unwrap();
        let project = store.create_project("Git".into()).unwrap();
        let lane = store.lanes(project.id.clone()).unwrap().remove(0);
        let (path, id) = crate::git::test_repository();
        let repo = json!({"project_id":project.id, "path":path});
        ok(call(&store, "set_project_repository", &repo));
        assert_eq!(ok(call(&store, "project_repository", &repo)), crate::git::repository(&path).unwrap());
        let task = store.create_task(lane.id, "Before".into(), false).unwrap();
        store.update_task(TaskItem { title: "Changed".into(), ..task.clone() }).unwrap();
        let saved = ok(call(&store, "set_task_commit", &json!({"task":task, "commit_id":&id[..7]})));
        assert_eq!(saved["title"], "Changed");
        assert_eq!(saved["commit_id"], id);
        assert!(saved["commit_date"].is_string());
        let unchanged = ok(call(&store, "set_task_commit", &json!({"task":saved, "commit_id":id})));
        assert_eq!(unchanged["commit_date"], saved["commit_date"]);
        let details = ok(call(&store, "commit_details", &json!({"project_id":project.id, "id":id})));
        assert_eq!(details["id"], id);
        assert!(details["text"].as_str().is_some_and(|text| !text.is_empty()));
        let cleared = ok(call(&store, "set_task_commit", &json!({"task":saved, "commit_id":null})));
        assert!(cleared["commit_date"].is_null());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn legacy_task_updates_preserve_commit_metadata_but_explicit_null_clears_it() {
        let store = ProjectStore::open(":memory:".into()).unwrap();
        let project = store.create_project("Git bridge".into()).unwrap();
        let lane = store.lanes(project.id.clone()).unwrap().remove(0);
        let (path, id) = crate::git::test_repository();
        store.set_project_repository(project.id.clone(), Some(path.clone())).unwrap();
        let mut task = store.create_task(lane.id, "Before".into(), false).unwrap();
        task.commit_id = Some(id);
        let saved = store.update_task(task).unwrap();
        store.set_project_repository(project.id, None).unwrap();
        std::fs::remove_dir_all(path).unwrap();
        let mut legacy = json!(saved);
        legacy.as_object_mut().unwrap().remove("commit_id");
        legacy.as_object_mut().unwrap().remove("commit_date");
        legacy["title"] = json!("Edited by Windows");
        let updated = ok(call(&store, "update_task", &json!({"task": legacy})));
        assert_eq!(updated["title"], "Edited by Windows");
        assert_eq!(updated["commit_id"], json!(saved.commit_id));
        assert_eq!(updated["commit_date"], json!(saved.commit_date));
        legacy["commit_id"] = Value::Null;
        let cleared = ok(call(&store, "update_task", &json!({"task": legacy})));
        assert!(cleared["commit_id"].is_null());
        assert!(cleared["commit_date"].is_null());
    }

    #[test]
    fn runs_store_methods_with_json_arguments() {
        let store = store();
        let project = ok(call(&store, "create_project", &json!({ "name": "Personal Website" })));
        assert_eq!(project["key"], "PW");
        let project_id = project["id"].as_str().unwrap();

        let lanes = ok(call(&store, "lanes", &json!({ "project_id": project_id })));
        let statuses: Vec<_> = lanes.as_array().unwrap().iter().map(|lane| lane["status"].clone()).collect();
        assert_eq!(statuses, [json!("backlog"), json!("todo"), json!("doing"), json!("done")]);

        let todo = lanes[1]["id"].as_str().unwrap();
        let mut task = ok(call(&store, "create_task", &json!({ "lane_id": todo, "title": "Write", "at_top": false })));
        assert_eq!(task["priority"], "none");
        task["priority"] = json!("high");
        task["due_date"] = json!("2026-12-01");
        let saved = ok(call(&store, "update_task", &json!({ "task": task })));
        assert_eq!(saved["priority"], "high");
        assert_eq!(saved["due_date"], "2026-12-01");
        let mut stale = task.clone();
        stale["priority"] = json!("none");
        let mut renamed = stale.clone();
        renamed["title"] = json!("Write more");
        let patched = ok(call(&store, "update_task_from", &json!({ "base": stale, "task": renamed })));
        assert_eq!((&patched["title"], &patched["priority"]), (&json!("Write more"), &json!("high")));

        let found = ok(call(&store, "search", &json!({ "query": "write", "limit": 10 })));
        assert_eq!(found["tasks"].as_array().unwrap().len(), 1);

        let history = ok(call(&store, "task_history", &json!({ "task_id": saved["id"] })));
        assert!(history.as_array().unwrap().iter().any(|change| change["field"] == "priority"));
        // Each entry carries its number; restoring the title entry sets that title again.
        let seq = history.as_array().unwrap().iter().find(|change| change["field"] == "title").unwrap()["seq"].clone();
        assert!(ok(call(&store, "restore_change", &json!({ "change": format!("t{seq}") }))).is_null());
        assert!(call(&store, "restore_change", &json!({ "change": "t0" })).get("error").is_some());

        let exported = ok(call(&store, "export_json", &Value::Null));
        let fresh = self::store();
        let summary = ok(call(&fresh, "import_json", &json!({ "json": exported, "mode": "replace" })));
        assert_eq!(summary, json!({ "projects": 1, "tasks": 1 }));
    }

    #[test]
    fn archives_and_restores_a_module() {
        let store = store();
        let project = ok(call(&store, "create_project", &json!({"name": "Mobile"})));
        let module = ok(call(
            &store,
            "create_module",
            &json!({"project_id": project["id"], "name": "Launch", "description": ""}),
        ));
        assert_eq!(module["archived"], false);
        for archived in [true, false] {
            let saved = ok(call(&store, "set_module_archived", &json!({"id": module["id"], "archived": archived})));
            assert_eq!(saved["archived"], archived);
            let modules = ok(call(&store, "modules", &json!({"project_id": project["id"]})));
            assert_eq!(modules[0]["archived"], archived);
        }
    }

    #[test]
    fn links_items_to_each_other_and_to_outside_items() {
        let store = store();
        let project = ok(call(&store, "create_project", &json!({ "name": "Website" })));
        let lanes = ok(call(&store, "lanes", &json!({ "project_id": project["id"] })));
        let todo = lanes[1]["id"].as_str().unwrap();
        let a = ok(call(&store, "create_task", &json!({ "lane_id": todo, "title": "A", "at_top": false })));
        let b = ok(call(&store, "create_task", &json!({ "lane_id": todo, "title": "B", "at_top": false })));

        let blocks = json!({ "source_item": a["id"], "kind": "blocks", "target_item": b["id"], "target_ref": null });
        let link = ok(call(&store, "create_item_link", &blocks));
        assert_eq!(call(&store, "create_item_link", &blocks)["error"]["kind"], "invalid_input");
        assert_eq!(ok(call(&store, "item_links", &json!({ "task_id": b["id"] }))).as_array().unwrap().len(), 1);
        assert_eq!(ok(call(&store, "blocked_task_ids", &json!({ "project_id": null }))), json!([b["id"]]));
        assert!(ok(call(&store, "delete_item_link", &json!({ "id": link["id"] }))).is_null());
        assert_eq!(ok(call(&store, "item_links", &json!({ "task_id": null }))), json!([]));

        let connect = json!({ "task_id": a["id"], "connector": "github", "outside_id": "o/r#24", "url": "https://x" });
        let outside = ok(call(&store, "connect_task", &connect));
        assert_eq!((&outside["connector"], &outside["outside_id"]), (&json!("github"), &json!("o/r#24")));
        let taken = json!({ "task_id": b["id"], "connector": "github", "outside_id": "o/r#24" });
        assert_eq!(call(&store, "connect_task", &taken)["error"]["kind"], "invalid_input");
        let found = ok(call(&store, "outside_link", &json!({ "connector": "github", "outside_id": "o/r#24" })));
        assert_eq!(found["task_id"], a["id"]);
        let state = json!({ "task_id": a["id"], "connector": "github", "agreed": "{\"title\":\"A\"}" });
        assert_eq!(ok(call(&store, "set_outside_state", &state))["agreed"], "{\"title\":\"A\"}");
        let all = ok(call(&store, "outside_links", &json!({ "task_id": null, "connector": "github" })));
        assert_eq!(all.as_array().unwrap().len(), 1);
        let gone = json!({ "task_id": a["id"], "connector": "github" });
        assert!(ok(call(&store, "disconnect_task", &gone)).is_null());
        assert!(ok(call(&store, "outside_link", &json!({ "connector": "github", "outside_id": "o/r#24" }))).is_null());

        let saved = json!({ "connector": "github", "set": { "position": "12", "cursor": "\"abc\"" } });
        assert_eq!(ok(call(&store, "set_connector_state", &saved))["position"], "12");
        let state = ok(call(&store, "connector_state", &json!({ "connector": "GitHub" })));
        assert_eq!(state, json!({ "position": "12", "cursor": "\"abc\"" }));
        let cleared = json!({ "connector": "github", "clear": true });
        assert_eq!(ok(call(&store, "set_connector_state", &cleared)), json!({}));
    }

    #[test]
    fn claims_and_releases_tasks_for_agents() {
        let store = store();
        let project = ok(call(&store, "create_project", &json!({ "name": "Website" })));
        let lanes = ok(call(&store, "lanes", &json!({ "project_id": project["id"] })));
        let task =
            ok(call(&store, "create_task", &json!({ "lane_id": lanes[1]["id"], "title": "Ship", "at_top": false })));

        let claimed = ok(call(&store, "claim_task", &json!({ "id": task["id"], "agent": "Claude" })));
        assert_eq!((claimed["agent"].clone(), claimed["agent_session"].clone()), (json!("claude"), json!("working")));
        assert_eq!(claimed["status"], "doing");
        let refused = call(&store, "claim_task", &json!({ "id": task["id"], "agent": "codex" }));
        assert_eq!(refused["error"]["kind"], "invalid_input");

        let blocked = ok(call(&store, "set_agent_session", &json!({ "id": task["id"], "session": "blocked" })));
        assert_eq!(blocked["agent_session"], "blocked");
        let released = ok(call(&store, "release_task", &json!({ "id": task["id"], "agent": null })));
        assert_eq!((released["agent"].clone(), released["agent_session"].clone()), (json!("claude"), json!("idle")));
        let taken = ok(call(&store, "claim_task", &json!({ "id": task["id"], "agent": "codex", "force": false })));
        assert_eq!(taken["agent"], "codex");
    }

    #[test]
    fn creates_a_project_from_a_draft() {
        let store = store();
        let draft = json!({
            "name": "Apartment Move", "key": "", "icon": "house.fill", "color": "",
            "theme_colors": ["#f2a65a"], "theme_mode": "dark", "theme_intensity": 60, "theme_grain": 10
        });
        let project = ok(call(&store, "create_project_from", &json!({ "draft": draft })));
        assert_eq!(project["key"], "AM");
        assert_eq!(project["theme_colors"], json!(["#F2A65A"]));
        assert_eq!(project["theme_mode"], "dark");
    }

    #[test]
    fn checks_a_project_key_before_there_is_a_project() {
        let store = store();
        assert_eq!(ok(call(&store, "check_project_key", &json!({ "key": " web2 " }))), "WEB2");
        for key in ["", "1AB", "A!", "TOOLONG"] {
            let answer = call(&store, "check_project_key", &json!({ "key": key }));
            assert_eq!(answer["error"]["kind"], "invalid_input", "{key}");
        }
    }

    #[test]
    fn reports_store_errors_by_kind() {
        let store = store();
        let answer = call(&store, "delete_task", &json!({ "id": "missing" }));
        assert_eq!(answer["error"]["kind"], "not_found");
        let answer = call(&store, "create_project", &json!({ "name": "  " }));
        assert_eq!(answer["error"]["kind"], "invalid_input");
    }

    #[test]
    fn refuses_unknown_methods_and_bad_arguments() {
        let store = store();
        assert_eq!(call(&store, "drop_everything", &Value::Null)["error"]["kind"], "bad_call");
        assert_eq!(call(&store, "lanes", &json!({}))["error"]["kind"], "bad_call");
        assert_eq!(
            call(&store, "move_task", &json!({ "id": "x", "lane_id": "y", "index": -1 }))["error"]["kind"],
            "bad_call"
        );
    }

    #[test]
    fn hub_methods_reach_the_connector_hub() {
        let root = std::env::temp_dir().join(format!("openboard-ffi-hub-{}", uuid::Uuid::new_v4()));
        let folder = root.join("source");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("run.cmd"), "").unwrap();
        let manifest = json!({
            "id": "echo", "name": "Echo", "version": "1.0.0", "contract": 1, "mode": "schedule", "every": "5m",
            "run": { "macos": "run.cmd", "linux": "run.cmd", "windows": "run.cmd" }, "permissions": ["read"],
            "settings": [
                { "key": "limit", "label": "Limit", "type": "number", "max": 100 },
                { "key": "drafts", "label": "Drafts", "type": "toggle" },
                { "key": "peers", "label": "Peers", "type": "list" }
            ],
            "project_settings": [{ "key": "repo", "label": "Repository", "type": "text", "required": true }]
        });
        std::fs::write(folder.join("connector.json"), manifest.to_string()).unwrap();
        let path = root.join("OpenBoard.sqlite").to_string_lossy().into_owned();
        let store = ProjectStore::open(path.clone()).unwrap();
        let project = store.create_project("Web".into()).unwrap().id;
        let hub = ConnectorHub::new(store, path);
        let run = |op: &str, args: Value| answer(hub_call(&hub, op, &args));

        assert_eq!(ok(run("inspect", json!({ "folder": folder })))["id"], "echo");
        assert_eq!(ok(run("add", json!({ "folder": folder })))["enabled"], false);
        let before = ok(run("generation", Value::Null)).as_u64().unwrap();
        for (key, value) in [("limit", "10"), ("drafts", "true"), ("peers", r#"["a","b"]"#)] {
            ok(run("set", json!({ "id": "echo", "key": key, "value_json": value })));
        }
        assert!(ok(run("generation", Value::Null)).as_u64().unwrap() > before);
        let saved = ok(run("get", json!({ "id": "echo" })))["values"].clone();
        let value = |key: &str| {
            let found = saved.as_array().unwrap().iter().find(|value| value["key"] == key).unwrap();
            serde_json::from_str::<Value>(found["value_json"].as_str().unwrap()).unwrap()
        };
        assert_eq!((value("limit"), value("drafts"), value("peers")), (json!(10.0), json!(true), json!(["a", "b"])));
        let refused = run("set", json!({ "id": "echo", "key": "limit", "value_json": "101" }));
        assert_eq!(refused["error"]["kind"], "invalid_input", "{refused}");

        // A project's settings and switch are its own.
        let of_project = json!({ "id": "echo", "project_id": project, "enabled": true });
        assert!(run("enable", of_project.clone()).get("error").is_some(), "a required setting is missing");
        ok(run("set", json!({ "id": "echo", "key": "repo", "value_json": "\"o/r\"", "project_id": project })));
        ok(run("enable", of_project.clone()));
        assert_eq!(ok(run("project", of_project))["enabled"], true);
        ok(run("every", json!({ "id": "echo", "every": "10m" })));
        assert_eq!(ok(run("list", Value::Null))[0]["every"], "10m");

        assert_eq!(run("launch", Value::Null)["error"]["kind"], "bad_call");
        assert_eq!(run("get", json!({}))["error"]["kind"], "bad_call");
        assert!(run("get", json!({ "id": "nobody" })).get("error").is_some());
        assert_eq!(ok(run("start", Value::Null)), true);
        ok(run("stop", Value::Null));
        ok(run("remove", json!({ "id": "echo" })));
        assert_eq!(ok(run("list", Value::Null)), json!([]));
        // Windows keeps the open store's file.
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_c_functions_round_trip_and_survive_bad_pointers() {
        unsafe {
            let path = CString::new(IN_MEMORY).unwrap();
            let mut error = std::ptr::null_mut();
            let handle = ob_store_open(path.as_ptr(), &mut error);
            assert!(!handle.is_null());
            assert!(error.is_null());

            let method = CString::new("create_project").unwrap();
            let args = CString::new(r#"{"name":"Reading List"}"#).unwrap();
            let answer = ob_store_call(handle, method.as_ptr(), args.as_ptr());
            let text = CStr::from_ptr(answer).to_str().unwrap().to_string();
            ob_string_free(answer);
            assert!(text.contains(r#""key":"RL""#), "{text}");

            let method_hub = CString::new("hub_list").unwrap();
            let answer = ob_store_call(handle, method_hub.as_ptr(), std::ptr::null());
            assert!(CStr::from_ptr(answer).to_str().unwrap().contains(r#""ok":[]"#));
            ob_string_free(answer);

            let answer = ob_store_call(handle, std::ptr::null(), std::ptr::null());
            assert!(CStr::from_ptr(answer).to_str().unwrap().contains("bad_call"));
            ob_string_free(answer);

            let answer = ob_store_call(std::ptr::null(), method.as_ptr(), args.as_ptr());
            assert!(CStr::from_ptr(answer).to_str().unwrap().contains("not open"));
            ob_string_free(answer);

            let bad = CString::new("{not json").unwrap();
            let answer = ob_store_call(handle, method.as_ptr(), bad.as_ptr());
            assert!(CStr::from_ptr(answer).to_str().unwrap().contains("not JSON"));
            ob_string_free(answer);

            ob_store_close(handle);
            ob_store_close(std::ptr::null_mut());
            ob_string_free(std::ptr::null_mut());

            let handle = ob_store_open(std::ptr::null(), &mut error);
            assert!(handle.is_null());
            assert!(!error.is_null());
            ob_string_free(error);
            assert_eq!(ob_abi_version(), ABI_VERSION);
        }
    }

    #[test]
    fn project_label_changes_roll_back_together() {
        let store = ProjectStore::open(":memory:".into()).unwrap();
        let mut project = store.create_project("Before".into()).unwrap();
        let label = store.create_label(project.id.clone(), "Keep".into(), "blue".into()).unwrap();
        project.name = "After".into();
        let mut added = label.clone();
        added.id.clear();
        added.name.clear();
        let mut args = json!({"project": project, "deleted": [label.id], "edits": [added]});
        assert!(call(&store, "save_project_labels", &args).get("error").is_some());
        assert_eq!(store.projects(false).unwrap()[0].name, "Before");
        assert!(store.labels(project.id.clone()).unwrap().iter().any(|item| item.id == label.id));
        args["edits"][0]["name"] = json!("Added");
        ok(call(&store, "save_project_labels", &args));
        let labels = store.labels(project.id).unwrap();
        assert!(labels.iter().any(|item| item.name == "Added"));
        assert!(!labels.iter().any(|item| item.id == label.id));
    }

    #[test]
    fn saves_project_settings_in_one_call() {
        let store = store();
        let project = ok(call(&store, "create_project", &json!({ "name": "Website" })));
        let mut label =
            ok(call(&store, "create_label", &json!({ "project_id": project["id"], "name": "Bug", "color": "red" })));
        label["name"] = json!("Defect");
        let args = json!({ "project": project, "labels": [label], "new_label_name": "Design", "new_label_color": "pink", "repository": null });
        ok(call(&store, "save_project_settings", &args));
        let labels = ok(call(&store, "labels", &json!({ "project_id": project["id"] })));
        let names: Vec<_> = labels.as_array().unwrap().iter().map(|label| label["name"].clone()).collect();
        assert_eq!(names, [json!("Defect"), json!("Design")]);
    }

    #[test]
    fn manages_attachments_through_ffi_dispatch() {
        let root = std::env::temp_dir().join(format!("openboard-attach-ffi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("note.txt");
        std::fs::write(&src, b"hello").unwrap();

        let store = ProjectStore::open(root.join("store.sqlite").to_string_lossy().into_owned()).unwrap();
        let project = ok(call(&store, "create_project", &json!({ "name": "Files" })));
        let lanes = ok(call(&store, "lanes", &json!({ "project_id": project["id"] })));
        let task =
            ok(call(&store, "create_task", &json!({ "lane_id": lanes[1]["id"], "title": "Attach", "at_top": false })));

        let added =
            ok(call(&store, "add_attachment", &json!({ "task_id": task["id"], "source_path": src.to_string_lossy() })));
        assert_eq!(added["filename"], "note.txt");
        assert_eq!(added["mime_type"], "text/plain");
        assert_eq!(added["size_bytes"], 5);

        let list = ok(call(&store, "attachments", &json!({ "task_id": task["id"] })));
        assert_eq!(list.as_array().unwrap().len(), 1);

        let path = ok(call(&store, "attachment_path", &json!({ "id": added["id"] })));
        let path_buf = std::path::PathBuf::from(path.as_str().unwrap());
        assert_eq!(std::fs::read(&path_buf).unwrap(), b"hello");

        assert!(ok(call(&store, "remove_attachment", &json!({ "id": added["id"] }))).is_null());
        assert!(!path_buf.exists());
        assert_eq!(ok(call(&store, "attachments", &json!({ "task_id": task["id"] }))), json!([]));

        let readded =
            ok(call(&store, "add_attachment", &json!({ "task_id": task["id"], "source_path": src.to_string_lossy() })));
        let bundle = root.join("bundle");
        let exported = ok(call(&store, "export_bundle", &json!({ "destination": bundle.to_string_lossy() })));
        assert_eq!(exported["attachments_copied"], 1);
        let project_bundle = root.join("project-bundle");
        let p_exported = ok(call(
            &store,
            "export_project_bundle",
            &json!({ "project_id": project["id"], "destination": project_bundle.to_string_lossy() }),
        ));
        assert_eq!(p_exported["attachments_copied"], 1);

        let dst = ProjectStore::open(root.join("dst/store.sqlite").to_string_lossy().into_owned()).unwrap();
        let imported =
            ok(call(&dst, "import_bundle", &json!({ "source": bundle.to_string_lossy(), "mode": "replace" })));
        assert_eq!(imported["attachments_copied"], 1);
        let dst_path = ok(call(&dst, "attachment_path", &json!({ "id": readded["id"] })));
        assert_eq!(std::fs::read(dst_path.as_str().unwrap()).unwrap(), b"hello");

        let backed_up = ok(call(&dst, "back_up_attachments", &json!({ "copying": true })));
        assert_eq!(backed_up, json!({ "copied": 1, "missing": 0 }));
        std::fs::remove_file(dst_path.as_str().unwrap()).unwrap();
        let file = root.join("export.json").to_string_lossy().into_owned();
        let restored = ok(call(&dst, "restore_attachments", &json!({ "imported_file": file })));
        assert_eq!(restored, json!({ "copied": 1, "missing": 0 }));

        drop(dst);
        drop(store);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
