//! Connectors: programs that keep OpenBoard in step with something else (another device, GitHub, a
//! backup folder). Each is a folder with `connector.json` and a program, installed in the
//! connectors folder beside the store. This module installs, configures, and runs them; the apps
//! and `openboard connector …` share it.
//!
//! Inside an installed connector's folder, `.openboard/` is ours: `settings.json` (what the person
//! chose, per device, never synced or exported), `status.json` (the last run), and `log.txt`.
//! Secrets are never in it (see `secrets.rs`).

pub mod app;
pub mod command;
pub mod guard;
pub mod manifest;
pub mod runner;
pub mod schedule;
pub mod scheduler;
pub mod secrets;

use schedule::Schedule;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::CoreError;
pub use manifest::{FieldKind, Manifest, Mode, Permission};
use secrets::Secrets;

const OURS: &str = ".openboard";

/// What the person chose for one connector on this device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub enabled: bool,
    /// The permissions the person agreed to; an update asking for more asks again.
    #[serde(default)]
    pub granted: Vec<Permission>,
    /// The person's own `every` (a duration or a cron line), never more often than the manifest's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<String>,
    #[serde(default)]
    pub settings: Map<String, Value>,
    /// Keys of secrets saved in the system's password store.
    #[serde(default)]
    pub secrets: Vec<String>,
    /// Per project id.
    #[serde(default)]
    pub projects: BTreeMap<String, ProjectSaved>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectSaved {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub settings: Map<String, Value>,
    #[serde(default)]
    pub secrets: Vec<String>,
}

/// What a run asked the person (a `{"question": …}` line). Each choice is one of its actions, which
/// runs when it's picked; until then the question stays with the last run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub title: String,
    #[serde(default)]
    pub message: String,
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub action: String,
    pub label: String,
    /// It does something that's hard to take back (the app shows it in red).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destructive: bool,
}

impl Question {
    /// Why it can't be shown: no title, one to three choices, each one of the manifest's actions.
    pub fn problem(&self, manifest: &Manifest) -> Option<String> {
        if self.title.trim().is_empty() {
            return Some("a question needs a title".into());
        }
        if self.choices.is_empty() || self.choices.len() > 3 {
            return Some("a question has one to three choices".into());
        }
        self.choices
            .iter()
            .find(|choice| !manifest.actions.iter().any(|action| action.id == choice.action))
            .map(|choice| format!("the choice '{}' isn't one of its actions", choice.action))
    }
}

/// How the last run went.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LastRun {
    pub call: String,
    pub started_at: i64,
    pub ended_at: i64,
    /// `None` when it was stopped or couldn't start.
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub error: String,
    /// The setting the error points at.
    #[serde(default)]
    pub setting: String,
    /// What it's waiting for the person to choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub manifest: Manifest,
    pub saved: Saved,
    pub last_run: Option<LastRun>,
    pub folder: PathBuf,
}

/// What adding a connector folder would do, for the person to agree to first.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub manifest: Manifest,
    /// The version installed now, when this is an update.
    pub installed: Option<String>,
    /// Permissions the person hasn't agreed to yet (all of them for a new connector).
    pub new_permissions: Vec<Permission>,
}

#[derive(Clone)]
pub struct Connectors {
    root: PathBuf,
    secrets: Secrets,
}

impl Connectors {
    pub fn at(root: PathBuf) -> Connectors {
        let secrets = Secrets::for_root(&root);
        Connectors { root, secrets }
    }

    /// The connectors of the store at `store_path`: the `Connectors` folder beside it
    /// (`connectors` on Linux), or `OPENBOARD_CONNECTORS`.
    pub fn for_store(store_path: &str) -> Connectors {
        if let Some(root) = std::env::var_os("OPENBOARD_CONNECTORS").filter(|value| !value.is_empty()) {
            return Connectors::at(PathBuf::from(root));
        }
        let name = if cfg!(any(target_os = "macos", windows)) { "Connectors" } else { "connectors" };
        if is_in_memory(store_path) {
            // No file for a connector to open, so no folder of its own either: never the working one.
            return Connectors::at(
                std::env::temp_dir().join(format!("openboard-in-memory-{}", std::process::id())).join(name),
            );
        }
        let parent = Path::new(store_path).parent().map(Path::to_path_buf).unwrap_or_default();
        Connectors::at(parent.join(name))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The plain file holding some of `id`'s secrets because the system had no password store
    /// (Linux without Secret Service), so it can be pointed out.
    pub fn secrets_in_file(&self, id: &str) -> Option<PathBuf> {
        self.secrets.fallback_holding(id)
    }

    pub fn list(&self) -> Result<Vec<Installed>, CoreError> {
        let Ok(entries) = std::fs::read_dir(&self.root) else { return Ok(Vec::new()) };
        let mut installed: Vec<Installed> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
            .filter(|name| manifest::is_connector_id(name))
            .filter_map(|id| self.get(&id).ok())
            .collect();
        installed.sort_by_key(|installed| installed.manifest.name.to_lowercase());
        Ok(installed)
    }

    pub fn get(&self, id: &str) -> Result<Installed, CoreError> {
        let folder = self.folder(id)?;
        let manifest = Manifest::read(&folder)?;
        Ok(Installed {
            saved: read_json(&folder.join(OURS).join("settings.json"))?.unwrap_or_default(),
            last_run: read_json(&folder.join(OURS).join("status.json"))?,
            manifest,
            folder,
        })
    }

    fn folder(&self, id: &str) -> Result<PathBuf, CoreError> {
        let folder = self.root.join(id);
        if !manifest::is_connector_id(id) || !folder.join("connector.json").is_file() {
            return Err(CoreError::invalid(format!("No connector '{id}' is installed.")));
        }
        Ok(folder)
    }

    /// Reads a connector folder without installing it: its manifest, and what it would add.
    pub fn inspect(&self, source: &Path) -> Result<Proposal, CoreError> {
        let manifest = Manifest::read(source)?;
        let current = self.get(&manifest.id).ok();
        let granted = current.as_ref().map(|installed| installed.saved.granted.clone()).unwrap_or_default();
        let mut new_permissions: Vec<Permission> =
            manifest.permissions.iter().copied().filter(|p| !granted.contains(p)).collect();
        new_permissions.sort();
        new_permissions.dedup();
        Ok(Proposal { installed: current.map(|installed| installed.manifest.version), manifest, new_permissions })
    }

    /// Copies a connector folder in, once the person agreed to its permissions. A newer version of
    /// an installed connector replaces its files and keeps what the person chose and its secrets.
    pub fn add(&self, source: &Path) -> Result<Installed, CoreError> {
        let proposal = self.inspect(source)?;
        let id = proposal.manifest.id.clone();
        std::fs::create_dir_all(&self.root)?;
        let target = self.root.join(&id);
        let incoming = self.root.join(format!(".{id}.new"));
        let outgoing = self.root.join(format!(".{id}.old"));
        for leftover in [&incoming, &outgoing] {
            if leftover.exists() {
                std::fs::remove_dir_all(leftover)?;
            }
        }
        copy_folder(source, &incoming)?;
        if target.exists() {
            let ours = target.join(OURS);
            if ours.exists() {
                std::fs::rename(&ours, incoming.join(OURS))?;
            }
            std::fs::rename(&target, &outgoing)?;
        }
        std::fs::rename(&incoming, &target)?;
        if outgoing.exists() {
            std::fs::remove_dir_all(&outgoing)?;
        }
        clear_quarantine(&target);
        let mut saved = self.get(&id)?.saved;
        saved.granted = proposal.manifest.permissions.clone();
        saved.granted.sort();
        saved.granted.dedup();
        // Settings the new version no longer has go; their secrets too.
        let manifest = &proposal.manifest;
        saved.settings.retain(|key, _| manifest.field(key, false).is_some());
        let gone = |key: &String, project: bool| {
            manifest.field(key, project).is_none_or(|field| field.kind != FieldKind::Secret)
        };
        let mut stale: Vec<String> = saved.secrets.iter().filter(|key| gone(key, false)).cloned().collect();
        saved.secrets.retain(|key| !gone(key, false));
        for (project, chosen) in &mut saved.projects {
            chosen.settings.retain(|key, _| manifest.field(key, true).is_some());
            stale.extend(chosen.secrets.iter().filter(|key| gone(key, true)).map(|key| format!("{project}/{key}")));
            chosen.secrets.retain(|key| !gone(key, true));
        }
        self.secrets.delete_many(&id, &stale)?;
        self.save(&id, &saved)?;
        self.get(&id)
    }

    /// Removes a connector, what the person chose for it, and its secrets. What it keeps in the
    /// store (`connector_state`) is the caller's to clear: this side has no store.
    pub fn remove(&self, id: &str) -> Result<(), CoreError> {
        let installed = self.get(id)?;
        self.secrets.delete_many(id, &all_accounts(&installed.saved))?;
        std::fs::remove_dir_all(&installed.folder)?;
        Ok(())
    }

    /// Puts a connector back as it was just after it was added: its settings, secrets, schedule,
    /// per-project choices, and last run go, and it's off. The permissions agreed to, its files,
    /// and its log stay. As with `remove`, the caller clears its `connector_state`.
    pub fn reset(&self, id: &str) -> Result<(), CoreError> {
        let installed = self.get(id)?;
        self.secrets.delete_many(id, &all_accounts(&installed.saved))?;
        self.save(id, &Saved { granted: installed.saved.granted, ..Saved::default() })?;
        let status = installed.folder.join(OURS).join("status.json");
        if status.exists() {
            std::fs::remove_file(status)?;
        }
        Ok(())
    }

    pub(crate) fn save(&self, id: &str, saved: &Saved) -> Result<(), CoreError> {
        write_json(&self.folder(id)?.join(OURS).join("settings.json"), saved)
    }

    pub(crate) fn save_last_run(&self, id: &str, last_run: &LastRun) -> Result<(), CoreError> {
        write_json(&self.folder(id)?.join(OURS).join("status.json"), last_run)
    }

    /// Saves one setting, for the connector or (with `project`, a project id) for one project.
    /// `value` is checked against the field's type; text from the command is read as that type.
    /// A secret goes to the system's password store; `None` removes the value.
    pub fn set(&self, id: &str, key: &str, value: Option<Value>, project: Option<&str>) -> Result<(), CoreError> {
        let installed = self.get(id)?;
        let field = installed.manifest.field(key, project.is_some()).ok_or_else(|| {
            let fields =
                if project.is_some() { &installed.manifest.project_settings } else { &installed.manifest.settings };
            let keys: Vec<&str> = fields.iter().map(|field| field.key.as_str()).collect();
            let level = if project.is_some() { "project setting" } else { "setting" };
            CoreError::invalid(format!(
                "{} has no {level} '{key}'. It has: {}.",
                installed.manifest.name,
                if keys.is_empty() { "none".to_string() } else { keys.join(", ") }
            ))
        })?;
        let mut saved = installed.saved;
        let account = project.map_or_else(|| key.to_string(), |project| format!("{project}/{key}"));
        let (settings, secrets) = match project {
            Some(project) => {
                let chosen = saved.projects.entry(project.to_string()).or_default();
                (&mut chosen.settings, &mut chosen.secrets)
            }
            None => (&mut saved.settings, &mut saved.secrets),
        };
        match (field.kind, value) {
            (FieldKind::Secret, Some(value)) => {
                let text = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
                if text.is_empty() {
                    return Err(CoreError::invalid(format!("{} can't be empty.", field.label)));
                }
                self.secrets.set(id, &account, &text)?;
                if !secrets.contains(&key.to_string()) {
                    secrets.push(key.to_string());
                }
            }
            (FieldKind::Secret, None) => {
                self.secrets.delete(id, &account)?;
                secrets.retain(|other| other != key);
            }
            (_, Some(value)) => {
                settings.insert(key.to_string(), coerce(field, value)?);
            }
            (_, None) => {
                settings.remove(key);
            }
        }
        self.save(id, &saved)
    }

    /// Turns the connector on or off, or (with `project`) its work for one project. Turning on
    /// needs its required settings.
    pub fn set_enabled(&self, id: &str, enabled: bool, project: Option<&str>) -> Result<(), CoreError> {
        let mut saved = self.get(id)?.saved;
        match project {
            Some(project) => saved.projects.entry(project.to_string()).or_default().enabled = enabled,
            None => saved.enabled = enabled,
        }
        if enabled {
            let mut probe = self.get(id)?;
            probe.saved = saved.clone();
            let missing = missing(&probe);
            if !missing.is_empty() {
                return Err(CoreError::invalid(format!("{} needs {} first.", probe.manifest.name, missing.join(", "))));
            }
        }
        self.save(id, &saved)
    }

    /// Runs a `schedule` connector less often than its manifest allows (never more often): a
    /// duration or a cron line, checked by the shortest wait between its runs.
    pub fn set_every(&self, id: &str, every: Option<String>) -> Result<(), CoreError> {
        let installed = self.get(id)?;
        let Some(own) = installed.manifest.schedule().filter(|_| installed.manifest.mode == Mode::Schedule) else {
            return Err(CoreError::invalid(format!("{} doesn't run on a schedule.", installed.manifest.name)));
        };
        let every = every.map(|every| every.trim().to_string()).filter(|every| !every.is_empty());
        if let Some(every) = &every {
            let chosen = Schedule::parse(every).map_err(|message| CoreError::invalid(format!("{message}.")))?;
            let fastest = own.shortest_gap();
            if chosen.shortest_gap() < fastest {
                return Err(CoreError::invalid(format!(
                    "{} runs at most every {}.",
                    installed.manifest.name,
                    schedule::format_gap(fastest)
                )));
            }
        }
        let mut saved = installed.saved;
        saved.every = every;
        self.save(id, &saved)
    }

    /// The settings a run gets on stdin, secrets included, and the projects it works for.
    pub(crate) fn settings_for_run(
        &self,
        installed: &Installed,
        projects: &[(String, String)],
    ) -> Result<(Value, Vec<String>), CoreError> {
        let id = &installed.manifest.id;
        // One read of the shared item for all of them.
        let mut stored = self.secrets.get_many(id, &all_accounts(&installed.saved))?;
        let mut secret_values = Vec::new();
        let mut reveal =
            |settings: &Map<String, Value>, secrets: &[String], prefix: &str, fields: &[manifest::Field]| {
                let mut all = Map::new();
                for field in fields {
                    if let Some(default) = &field.default {
                        all.insert(field.key.clone(), default.clone());
                    }
                }
                all.extend(settings.clone());
                for key in secrets {
                    if let Some(value) = stored.remove(&format!("{prefix}{key}")) {
                        secret_values.push(value.clone());
                        all.insert(key.clone(), Value::String(value));
                    }
                }
                Ok::<_, CoreError>(Value::Object(all))
            };
        let settings = reveal(&installed.saved.settings, &installed.saved.secrets, "", &installed.manifest.settings)?;
        let mut listed = Vec::new();
        for (project_id, key) in projects {
            let Some(chosen) = installed.saved.projects.get(project_id).filter(|chosen| chosen.enabled) else {
                continue;
            };
            let settings = reveal(
                &chosen.settings,
                &chosen.secrets,
                &format!("{project_id}/"),
                &installed.manifest.project_settings,
            )?;
            listed.push(json!({ "id": project_id, "key": key, "settings": settings }));
        }
        let input = json!({ "contract": manifest::CONTRACT, "settings": settings, "projects": listed });
        Ok((input, secret_values))
    }
}

/// The accounts of every secret saved for a connector: its own, and `project/key` per project.
fn all_accounts(saved: &Saved) -> Vec<String> {
    let mut accounts = saved.secrets.clone();
    for (project, chosen) in &saved.projects {
        accounts.extend(chosen.secrets.iter().map(|key| format!("{project}/{key}")));
    }
    accounts
}

/// Required settings still missing, for the connector and each project it's on for.
pub fn missing(installed: &Installed) -> Vec<String> {
    let has = |settings: &Map<String, Value>, secrets: &[String], field: &manifest::Field| {
        secrets.contains(&field.key)
            || settings.get(&field.key).or(field.default.as_ref()).is_some_and(|value| match value {
                Value::Null => false,
                Value::String(text) => !text.trim().is_empty(),
                _ => true,
            })
    };
    let mut missing: Vec<String> = installed
        .manifest
        .settings
        .iter()
        .filter(|field| field.required && !has(&installed.saved.settings, &installed.saved.secrets, field))
        .map(|field| field.label.clone())
        .collect();
    for chosen in installed.saved.projects.values().filter(|chosen| chosen.enabled) {
        for field in installed.manifest.project_settings.iter().filter(|field| field.required) {
            if !has(&chosen.settings, &chosen.secrets, field) && !missing.contains(&field.label) {
                missing.push(field.label.clone());
            }
        }
    }
    missing
}

/// A value for `field`, from JSON or from text typed on the command line.
fn coerce(field: &manifest::Field, value: Value) -> Result<Value, CoreError> {
    let label = &field.label;
    let text = value.as_str().map(str::trim).map(str::to_string);
    let bad = |what: &str| CoreError::invalid(format!("{label} takes {what}."));
    Ok(match field.kind {
        FieldKind::Secret => unreachable!("secrets are saved apart"),
        FieldKind::Number => {
            let number = value
                .as_f64()
                .or_else(|| text.as_deref().and_then(|t| t.parse().ok()))
                .filter(|n| n.is_finite())
                .ok_or_else(|| bad("a finite number"))?;
            if field.min.is_some_and(|min| number < min) || field.max.is_some_and(|max| number > max) {
                return Err(bad(&format!(
                    "a number from {} to {}",
                    field.min.map_or("any".into(), |n| n.to_string()),
                    field.max.map_or("any".into(), |n| n.to_string())
                )));
            }
            json!(number)
        }
        FieldKind::Toggle => {
            let on = match (&value, text.as_deref().map(str::to_lowercase).as_deref()) {
                (Value::Bool(on), _) => *on,
                (_, Some("true" | "yes" | "on" | "1")) => true,
                (_, Some("false" | "no" | "off" | "0")) => false,
                _ => return Err(bad("on or off")),
            };
            json!(on)
        }
        FieldKind::List => match value {
            Value::Array(items) if items.iter().all(Value::is_string) => Value::Array(items),
            Value::String(lines) => {
                json!(lines.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>())
            }
            _ => return Err(bad("a list of lines")),
        },
        FieldKind::Mapping => match value {
            Value::Object(map) if map.values().all(Value::is_string) => Value::Object(map),
            Value::String(text) => match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) if map.values().all(Value::is_string) => Value::Object(map),
                _ => return Err(bad("a mapping, like {\"Open\": \"To Do\"}")),
            },
            _ => return Err(bad("a mapping, like {\"Open\": \"To Do\"}")),
        },
        _ => {
            let text = text.ok_or_else(|| bad("text"))?;
            if field.required && text.is_empty() {
                return Err(CoreError::invalid(format!("{label} can't be empty.")));
            }
            match field.kind {
                FieldKind::Url if !(text.starts_with("https://") || text.starts_with("http://")) => {
                    return Err(bad("a web address starting with https://"));
                }
                FieldKind::Folder | FieldKind::File if !Path::new(&text).is_absolute() => {
                    return Err(bad("a full path"));
                }
                FieldKind::Duration if manifest::parse_duration(&text).is_none() => {
                    return Err(bad("a duration like 30s, 5m, or 1h"));
                }
                FieldKind::Choice if field.options_from.is_none() && !field.options.contains(&text) => {
                    return Err(bad(&format!("one of: {}", field.options.join(", "))));
                }
                _ => {}
            }
            Value::String(text)
        }
    })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, CoreError> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| CoreError::Storage { message: format!("{} can't be read ({error}).", path.display()) }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.new");
    std::fs::write(&temporary, serde_json::to_string_pretty(value).unwrap_or_default())?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

/// Copies a connector folder, leaving out our own `.openboard` folder. Links are refused: a
/// connector's files are its own, and a link could lead anywhere.
fn copy_folder(source: &Path, target: &Path) -> Result<(), CoreError> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == OURS {
            continue;
        }
        let kind = entry.file_type()?;
        let to = target.join(&name);
        if kind.is_symlink() {
            let _ = std::fs::remove_dir_all(target);
            return Err(CoreError::invalid(format!(
                "{} is a link; a connector folder holds its own files.",
                entry.path().display()
            )));
        } else if kind.is_dir() {
            copy_folder(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// The person agreed to add it, so its downloaded files may run (macOS marks them otherwise).
fn clear_quarantine(folder: &Path) {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(folder)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// When a `schedule` connector that's on runs next (milliseconds): after its last run by its
/// `every`, now if a duration never ran, the coming time of a cron line that never ran.
pub fn next_run(installed: &Installed) -> Option<i64> {
    let saved = &installed.saved;
    let on = saved.enabled || saved.projects.values().any(|project| project.enabled);
    if installed.manifest.mode != Mode::Schedule || !on || !missing(installed).is_empty() {
        return None;
    }
    let every = saved.every.as_deref().or(installed.manifest.every.as_deref())?;
    let schedule = Schedule::parse(every).ok()?;
    let now = crate::db::now_millis();
    match &installed.last_run {
        Some(run) => schedule.next_after(run.started_at).map(|next| next.max(now)),
        None if schedule.is_cron() => schedule.next_after(now),
        None => Some(now),
    }
}

/// A store with no file (tests): connectors, which open the store by its path, can't run on it.
pub fn is_in_memory(store_path: &str) -> bool {
    let path = store_path.trim();
    path.is_empty() || path == crate::store::IN_MEMORY
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A connector folder in a fresh temporary place, with a shell script as its program.
    pub(crate) fn fixture(manifest: Value, script: &str) -> (PathBuf, Connectors) {
        let base = std::env::temp_dir().join(format!("openboard-connector-{}", uuid::Uuid::new_v4()));
        let source = base.join("source");
        std::fs::create_dir_all(source.join("bin")).unwrap();
        std::fs::write(source.join("connector.json"), manifest.to_string()).unwrap();
        let program = source.join("bin/run");
        std::fs::write(&program, script).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::copy(&program, source.join("bin/run.exe")).unwrap();
        let root = base.join("Connectors");
        let connectors = Connectors { secrets: Secrets::File(root.join("secrets.json")), root };
        (source, connectors)
    }

    fn sample() -> Value {
        json!({
            "id": "github", "name": "GitHub Issues", "version": "0.1.0",
            "run": { "macos": "bin/run", "linux": "bin/run", "windows": "bin/run.exe" },
            "mode": "schedule", "every": "5m", "permissions": ["read", "links"],
            "settings": [
                { "key": "token", "label": "Token", "type": "secret", "required": true },
                { "key": "server", "label": "Server", "type": "url", "default": "https://api.github.com" },
                { "key": "limit", "label": "Limit", "type": "number", "min": 1, "max": 100 },
                { "key": "peers", "label": "Peers", "type": "list" }
            ],
            "project_settings": [
                { "key": "repo", "label": "Repository", "type": "text", "required": true },
                { "key": "direction", "label": "Direction", "type": "choice", "options": ["Both ways", "Only bring in"] }
            ],
            "contract": 1
        })
    }

    #[test]
    fn required_settings_need_values_before_a_connector_can_run() {
        let mut manifest = sample();
        manifest["settings"] = json!([
            { "key": "name", "label": "Name", "type": "text", "required": true },
            { "key": "limit", "label": "Limit", "type": "number", "required": true },
            { "key": "drafts", "label": "Drafts", "type": "toggle", "required": true, "default": false }
        ]);
        let (source, connectors) = fixture(manifest, "");
        connectors.add(&source).unwrap();
        let set = |key: &str, value: Value| connectors.set("github", key, Some(value), None);
        set("name", json!("Example")).unwrap();
        set("limit", json!(0)).unwrap();
        assert!(set("name", json!("  ")).is_err());
        for invalid in ["NaN", "inf", "-inf", "1e999"] {
            assert!(set("limit", json!(invalid)).is_err(), "{invalid}");
        }
        let mut installed = connectors.get("github").unwrap();
        assert_eq!(installed.saved.settings["name"], "Example");
        assert_eq!(installed.saved.settings["limit"], 0.0);
        assert!(missing(&installed).is_empty(), "zero and false count");
        assert!(connectors.set("github", "repo", Some(json!(" ")), Some("p1")).is_err());
        assert!(connectors.set_enabled("github", true, Some("p1")).is_err());

        // Older versions could store empty text and serialize non-finite numbers as null.
        installed.saved.settings.insert("name".into(), json!(" "));
        installed.saved.settings.insert("limit".into(), Value::Null);
        connectors.save("github", &installed.saved).unwrap();
        assert_eq!(missing(&installed), ["Name", "Limit"]);
        assert!(connectors.set_enabled("github", true, None).is_err());
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_connector_is_added_configured_updated_and_removed() {
        let (source, connectors) = fixture(sample(), "#!/bin/sh\n");
        assert!(connectors.list().unwrap().is_empty());
        let proposal = connectors.inspect(&source).unwrap();
        assert_eq!((proposal.installed, proposal.new_permissions), (None, vec![Permission::Read, Permission::Links]));
        connectors.add(&source).unwrap();
        assert_eq!(connectors.list().unwrap()[0].manifest.id, "github");

        // Settings are checked by type; a secret goes to the password store, not the settings file.
        assert!(connectors.set("github", "nope", Some(json!("x")), None).is_err());
        assert!(connectors.set("github", "server", Some(json!("ftp://x")), None).is_err());
        assert!(connectors.set("github", "limit", Some(json!("500")), None).is_err());
        connectors.set("github", "limit", Some(json!("50")), None).unwrap();
        connectors.set("github", "peers", Some(json!("a\n\nb\n")), None).unwrap();
        assert!(connectors.set_enabled("github", true, None).unwrap_err().to_string().contains("Token"));
        connectors.set("github", "token", Some(json!("s3cret")), None).unwrap();
        connectors.set_enabled("github", true, None).unwrap();
        assert!(connectors.set("github", "direction", Some(json!("Sideways")), Some("p1")).is_err());
        connectors.set("github", "direction", Some(json!("Only bring in")), Some("p1")).unwrap();
        assert!(connectors.set_enabled("github", true, Some("p1")).unwrap_err().to_string().contains("Repository"));
        connectors.set("github", "repo", Some(json!("o/r")), Some("p1")).unwrap();
        connectors.set_enabled("github", true, Some("p1")).unwrap();
        let installed = connectors.get("github").unwrap();
        assert_eq!(
            installed.saved.settings,
            json!({ "limit": 50.0, "peers": ["a", "b"] }).as_object().unwrap().clone()
        );
        let file = std::fs::read_to_string(installed.folder.join(OURS).join("settings.json")).unwrap();
        assert!(!file.contains("s3cret"));
        let (input, secrets) = connectors
            .settings_for_run(&installed, &[("p1".into(), "WEB".into()), ("p2".into(), "APP".into())])
            .unwrap();
        assert_eq!(secrets, ["s3cret"]);
        assert_eq!(input["settings"]["token"], "s3cret");
        assert_eq!(input["settings"]["server"], "https://api.github.com");
        assert_eq!(
            input["projects"],
            json!([{ "id": "p1", "key": "WEB", "settings": { "repo": "o/r", "direction": "Only bring in" } }])
        );

        assert!(connectors.set_every("github", Some("1m".into())).is_err());
        // A cron line, checked by its shortest wait: every minute is too often, weekdays at 9 not.
        let error = connectors.set_every("github", Some("* * * * *".into())).unwrap_err();
        assert!(error.to_string().contains("at most every 5m"), "{error}");
        assert!(connectors.set_every("github", Some("0 9 * * 1-5 *".into())).is_err());
        connectors.set_every("github", Some(" 0 9 * * 1-5 ".into())).unwrap();
        assert_eq!(connectors.get("github").unwrap().saved.every.as_deref(), Some("0 9 * * 1-5"));
        connectors.set_every("github", Some("1h".into())).unwrap();

        // A newer version asking for more keeps what was chosen and asks only for what's new.
        let mut newer = sample();
        newer["version"] = json!("0.2.0");
        newer["permissions"] = json!(["read", "links", "write-tasks"]);
        newer["settings"].as_array_mut().unwrap().retain(|field| field["key"] != "peers");
        std::fs::write(source.join("connector.json"), newer.to_string()).unwrap();
        let proposal = connectors.inspect(&source).unwrap();
        assert_eq!(
            (proposal.installed.as_deref(), proposal.new_permissions),
            (Some("0.1.0"), vec![Permission::WriteTasks])
        );
        let updated = connectors.add(&source).unwrap();
        assert_eq!(updated.manifest.version, "0.2.0");
        assert!(updated.saved.enabled && updated.saved.every.as_deref() == Some("1h"));
        assert!(!updated.saved.settings.contains_key("peers"));
        assert_eq!(connectors.secrets.get("github", "token").unwrap().as_deref(), Some("s3cret"));

        connectors.remove("github").unwrap();
        assert!(connectors.list().unwrap().is_empty());
        assert_eq!(connectors.secrets.get("github", "token").unwrap(), None);
        assert!(connectors.get("github").is_err());
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_folder_with_a_link_or_a_program_outside_is_refused() {
        #[cfg(unix)]
        let (source, connectors) = fixture(sample(), "#!/bin/sh\n");
        #[cfg(not(unix))]
        let (source, _) = fixture(sample(), "#!/bin/sh\n");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", source.join("hosts")).unwrap();
            assert!(connectors.add(&source).unwrap_err().to_string().contains("is a link"));
            std::fs::remove_file(source.join("hosts")).unwrap();
            std::fs::remove_file(source.join("bin/run")).unwrap();
            std::os::unix::fs::symlink("/bin/sh", source.join("bin/run")).unwrap();
            assert!(connectors.inspect(&source).unwrap_err().to_string().contains("inside its folder"));
        }
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }
}
