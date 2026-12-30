//! Connectors for the apps: one `ConnectorHub` per open store, exported to Swift (UniFFI). It lists
//! and configures connectors, runs the scheduler while the app is open, and keeps what is running
//! now, so the app can poll `generation()` once a second and reload only when something changed.
//! Setting values cross as JSON text, the way `connector.json` and `settings.json` hold them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use super::manifest::{ActionInput, Field, FieldKind};
use super::runner::{Call, helper_path};
use super::scheduler::{Event, Scheduler, Timing};
use super::{Connectors, Installed, Mode, missing};
use crate::error::CoreError;
use crate::store::ProjectStore;

/// How long Validate and a menu's options may take.
const QUESTION_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorField {
    pub key: String,
    pub label: String,
    /// `text`, `secret`, `url`, `number`, `toggle`, `choice`, `list`, `folder`, `file`, `duration`,
    /// `project`, `lane`, `label`, `module`, or `mapping`.
    pub kind: String,
    pub help: String,
    pub link: String,
    pub placeholder: String,
    pub default_json: Option<String>,
    pub required: bool,
    pub pattern: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<String>,
    pub options_from: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorValue {
    pub key: String,
    /// The saved value as JSON, or none; never a secret's value.
    pub value_json: Option<String>,
    pub secret_saved: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorActionInfo {
    pub id: String,
    pub label: String,
    /// "", "file", or "folder".
    pub input: String,
}

/// What a run asked the person; each choice runs one of its actions (`run_action`).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorQuestion {
    pub title: String,
    pub message: String,
    pub choices: Vec<ConnectorChoice>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorChoice {
    pub action: String,
    pub label: String,
    pub destructive: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorPermission {
    pub name: String,
    pub means: String,
    /// Not agreed to yet: new, or added by an update.
    pub is_new: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorRun {
    pub call: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub exit_code: Option<i32>,
    pub status: String,
    pub error: String,
    pub setting: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub homepage: String,
    /// `schedule`, `always`, `on-change`, or `manual`.
    pub mode: String,
    /// How often a `schedule` connector runs here, and the fastest its manifest allows.
    pub every: String,
    pub fastest: String,
    /// The shortest wait its manifest allows between runs, in seconds, for the choices offered.
    pub fastest_seconds: u64,
    /// When it runs next, if it's a `schedule` connector that's on (milliseconds).
    pub next_run: Option<i64>,
    pub enabled: bool,
    pub permissions: Vec<ConnectorPermission>,
    pub check: bool,
    /// It tidies up outside OpenBoard when removed or reset (`on_remove`).
    pub on_remove: bool,
    pub settings: Vec<ConnectorField>,
    pub project_settings: Vec<ConnectorField>,
    pub values: Vec<ConnectorValue>,
    pub actions: Vec<ConnectorActionInfo>,
    /// Labels of required settings still empty, for the connector and the projects it's on for.
    pub missing: Vec<String>,
    /// Ids of the projects that turned it on.
    pub projects: Vec<String>,
    pub last_run: Option<ConnectorRun>,
    pub running: bool,
    /// The newest status line of the run going on now.
    pub live_status: String,
    pub progress: Option<f64>,
    /// Why it needs a look (a failed run, a missing setting, a question), or empty.
    pub attention: String,
    /// What its last run asked, waiting for a choice.
    pub question: Option<ConnectorQuestion>,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorProjectInfo {
    pub enabled: bool,
    pub values: Vec<ConnectorValue>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorProposal {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub homepage: String,
    pub installed_version: Option<String>,
    pub permissions: Vec<ConnectorPermission>,
}

/// What Validate or an action answered.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorAnswer {
    pub ok: bool,
    pub message: String,
    /// The setting the answer points at, if any.
    pub setting: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectorOption {
    pub value: String,
    pub label: String,
}

#[derive(Default)]
struct Live {
    generation: u64,
    /// Running connectors: their newest status line and progress.
    running: HashMap<String, (String, Option<f64>)>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Object))]
pub struct ConnectorHub {
    connectors: Connectors,
    store: Arc<ProjectStore>,
    store_path: String,
    scheduler: Mutex<Option<Scheduler>>,
    live: Arc<Mutex<Live>>,
}

impl ConnectorHub {
    fn changed(&self) {
        lock(&self.live).generation += 1;
        if let Some(scheduler) = lock(&self.scheduler).as_ref() {
            scheduler.poke();
        }
    }

    fn info(&self, installed: &Installed) -> ConnectorInfo {
        let manifest = &installed.manifest;
        let saved = &installed.saved;
        let live = lock(&self.live);
        let running = live.running.get(&manifest.id);
        let missing = missing(installed);
        let projects: Vec<String> =
            saved.projects.iter().filter(|(_, chosen)| chosen.enabled).map(|(id, _)| id.clone()).collect();
        let last_run = installed.last_run.as_ref().map(|run| ConnectorRun {
            call: run.call.clone(),
            started_at: run.started_at,
            ended_at: run.ended_at,
            exit_code: run.exit_code,
            status: run.status.clone(),
            error: run.error.clone(),
            setting: run.setting.clone(),
        });
        let on = saved.enabled || !projects.is_empty();
        let question =
            installed.last_run.as_ref().and_then(|run| run.question.as_ref()).map(|question| ConnectorQuestion {
                title: question.title.clone(),
                message: question.message.clone(),
                choices: question
                    .choices
                    .iter()
                    .map(|choice| ConnectorChoice {
                        action: choice.action.clone(),
                        label: choice.label.clone(),
                        destructive: choice.destructive,
                    })
                    .collect(),
            });
        let attention = match &installed.last_run {
            _ if saved.enabled && !missing.is_empty() => format!("Needs {}.", missing.join(", ")),
            _ if running.is_none() && question.is_some() => {
                question.as_ref().map(|q| q.title.clone()).unwrap_or_default()
            }
            Some(run) if on && running.is_none() && !run.error.is_empty() => run.error.clone(),
            _ => String::new(),
        };
        ConnectorInfo {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            author: manifest.author.clone(),
            homepage: manifest.homepage.clone(),
            mode: mode_name(manifest.mode).into(),
            every: saved.every.clone().or(manifest.every.clone()).unwrap_or_default(),
            fastest: manifest.every.clone().unwrap_or_default(),
            fastest_seconds: manifest.schedule().map_or(0, |schedule| schedule.shortest_gap()),
            next_run: super::next_run(installed),
            enabled: saved.enabled,
            permissions: manifest
                .permissions
                .iter()
                .map(|permission| ConnectorPermission {
                    name: permission.as_str().into(),
                    means: permission.description().into(),
                    is_new: !saved.granted.contains(permission),
                })
                .collect(),
            check: manifest.check,
            on_remove: manifest.on_remove,
            settings: manifest.settings.iter().map(field).collect(),
            project_settings: manifest.project_settings.iter().map(field).collect(),
            values: values(&manifest.settings, &saved.settings, &saved.secrets),
            actions: manifest
                .actions
                .iter()
                .filter(|action| !action.hidden)
                .map(|action| ConnectorActionInfo {
                    id: action.id.clone(),
                    label: action.label.clone(),
                    input: match action.input {
                        Some(ActionInput::File) => "file".into(),
                        Some(ActionInput::Folder) => "folder".into(),
                        None => String::new(),
                    },
                })
                .collect(),
            missing,
            projects,
            last_run,
            running: running.is_some(),
            live_status: running.map(|(status, _)| status.clone()).unwrap_or_default(),
            progress: running.and_then(|(_, progress)| *progress),
            attention,
            question,
            folder: installed.folder.to_string_lossy().into_owned(),
        }
    }

    fn setting(&self) -> Result<super::runner::Setting, CoreError> {
        super::command::setting(&self.store, &self.store_path)
    }

    /// A question to the program (check, options), answered within a minute.
    fn ask(&self, id: &str, call: &Call) -> Result<super::runner::Outcome, CoreError> {
        let outcome = self.connectors.call(id, call, &self.setting()?, Some(QUESTION_LIMIT), None, |_| {})?;
        Ok(outcome)
    }
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
impl ConnectorHub {
    #[cfg_attr(feature = "uniffi", uniffi::constructor)]
    pub fn new(store: Arc<ProjectStore>, store_path: String) -> Arc<Self> {
        Arc::new(ConnectorHub {
            connectors: Connectors::for_store(&store_path),
            store,
            store_path,
            scheduler: Mutex::new(None),
            live: Arc::default(),
        })
    }

    /// Starts running connectors by their mode. False when another process (`openboard connector
    /// serve`) runs them already; the app then only shows and configures them.
    pub fn start(&self) -> bool {
        let mut scheduler = lock(&self.scheduler);
        if scheduler.is_some() {
            return true;
        }
        if super::is_in_memory(&self.store_path) {
            return false;
        }
        let live = Arc::clone(&self.live);
        let started = Scheduler::start(
            self.connectors.clone(),
            Arc::clone(&self.store),
            self.store_path.clone(),
            helper_path(),
            Timing::default(),
            move |event| {
                let mut live = lock(&live);
                match event {
                    Event::Started { id } => {
                        live.running.insert(id, (String::new(), None));
                    }
                    Event::Line { id, line } => {
                        let entry = live.running.entry(id).or_default();
                        if let Some(status) = line.get("status").and_then(Value::as_str) {
                            entry.0 = status.to_string();
                        }
                        if let Some(progress) = line.get("progress").and_then(Value::as_f64) {
                            entry.1 = Some(progress.clamp(0.0, 1.0));
                        }
                    }
                    Event::Ended { id, .. } => {
                        live.running.remove(&id);
                    }
                }
                live.generation += 1;
            },
        );
        match started {
            Ok(started) => {
                *scheduler = Some(started);
                true
            }
            Err(_) => false,
        }
    }

    /// Stops every run and the scheduler; the app calls it when it quits.
    pub fn stop(&self) {
        if let Some(scheduler) = lock(&self.scheduler).take() {
            scheduler.shutdown();
        }
        lock(&self.live).running.clear();
    }

    /// Goes up whenever something about the connectors changed; the app reloads when it moves.
    pub fn generation(&self) -> u64 {
        lock(&self.live).generation
    }

    pub fn list(&self) -> Result<Vec<ConnectorInfo>, CoreError> {
        Ok(self.connectors.list()?.iter().map(|installed| self.info(installed)).collect())
    }

    pub fn get(&self, id: String) -> Result<ConnectorInfo, CoreError> {
        Ok(self.info(&self.connectors.get(&id)?))
    }

    /// What adding `folder` would do, to show before asking.
    pub fn inspect(&self, folder: String) -> Result<ConnectorProposal, CoreError> {
        let proposal = self.connectors.inspect(Path::new(&folder))?;
        let manifest = &proposal.manifest;
        Ok(ConnectorProposal {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            author: manifest.author.clone(),
            homepage: manifest.homepage.clone(),
            installed_version: proposal.installed.clone(),
            permissions: manifest
                .permissions
                .iter()
                .map(|permission| ConnectorPermission {
                    name: permission.as_str().into(),
                    means: permission.description().into(),
                    is_new: proposal.new_permissions.contains(permission),
                })
                .collect(),
        })
    }

    /// Adds or updates the connector in `folder`, after the person agreed to what `inspect` showed.
    pub fn add(&self, folder: String) -> Result<ConnectorInfo, CoreError> {
        let installed = self.connectors.add(Path::new(&folder))?;
        self.changed();
        Ok(self.info(&installed))
    }

    /// Removes it, after it tidied up outside OpenBoard if its manifest asks to (`on_remove`).
    /// Answers what went wrong tidying up, empty when nothing did; the remove happens anyway.
    /// Blocks while the connector tidies up, for up to 30 seconds.
    pub fn remove(&self, id: String) -> Result<String, CoreError> {
        if let Some(scheduler) = lock(&self.scheduler).as_ref() {
            scheduler.stop_run(&id);
        }
        let untidy = self.setting().map(|setting| self.connectors.tidy_up(&id, &setting)).unwrap_or_default();
        self.connectors.remove(&id)?;
        self.store.set_connector_state(id, HashMap::new(), Vec::new(), true)?;
        self.changed();
        Ok(untidy)
    }

    /// Puts the connector back as just added: settings, secrets, schedule, last run, and what it
    /// kept in the store (its place in the change feed and its values) go, and it's off. It tidies
    /// up first, and answers, as `remove` does.
    pub fn reset(&self, id: String) -> Result<String, CoreError> {
        if let Some(scheduler) = lock(&self.scheduler).as_ref() {
            scheduler.stop_run(&id);
        }
        let untidy = self.setting().map(|setting| self.connectors.tidy_up(&id, &setting)).unwrap_or_default();
        self.connectors.reset(&id)?;
        self.store.set_connector_state(id, HashMap::new(), Vec::new(), true)?;
        self.changed();
        Ok(untidy)
    }

    /// Saves a setting (`value_json` none clears it); for a project when `project_id` is given.
    pub fn set_value(
        &self,
        id: String,
        key: String,
        value_json: Option<String>,
        project_id: Option<String>,
    ) -> Result<(), CoreError> {
        let value = match value_json {
            Some(text) => Some(
                serde_json::from_str::<Value>(&text)
                    .map_err(|_| CoreError::invalid(format!("The value for '{key}' isn't JSON.")))?,
            ),
            None => None,
        };
        if let (Some(project), Some(Value::String(name))) = (&project_id, &value) {
            self.check_name(&id, &key, project, name)?;
        }
        self.connectors.set(&id, &key, value, project_id.as_deref())?;
        self.changed();
        Ok(())
    }

    pub fn set_enabled(&self, id: String, enabled: bool, project_id: Option<String>) -> Result<(), CoreError> {
        self.connectors.set_enabled(&id, enabled, project_id.as_deref())?;
        if !enabled
            && project_id.is_none()
            && let Some(scheduler) = lock(&self.scheduler).as_ref()
        {
            scheduler.stop_run(&id);
        }
        self.changed();
        Ok(())
    }

    /// A lane, label, or module setting must name one the project has (a lane may be a status word).
    fn check_name(&self, id: &str, key: &str, project: &str, name: &str) -> Result<(), CoreError> {
        let installed = self.connectors.get(id)?;
        let Some(field) = installed.manifest.field(key, true) else { return Ok(()) };
        let names: Vec<String> = match field.kind {
            FieldKind::Lane => {
                let mut names: Vec<String> =
                    self.store.lanes(project.to_string())?.into_iter().map(|lane| lane.name).collect();
                names.extend(["backlog", "todo", "doing", "done"].map(String::from));
                names
            }
            FieldKind::Label => self.store.labels(project.to_string())?.into_iter().map(|label| label.name).collect(),
            FieldKind::Module => {
                self.store.modules(project.to_string())?.into_iter().map(|module| module.name).collect()
            }
            _ => return Ok(()),
        };
        if name.trim().is_empty() || names.iter().any(|known| known.eq_ignore_ascii_case(name.trim())) {
            return Ok(());
        }
        let kind = match field.kind {
            FieldKind::Lane => "lane",
            FieldKind::Label => "label",
            _ => "module",
        };
        Err(CoreError::invalid(format!("This project has no {kind} '{}'.", name.trim())))
    }

    /// How often a `schedule` connector runs; none goes back to its own pace.
    pub fn set_every(&self, id: String, every: Option<String>) -> Result<(), CoreError> {
        self.connectors.set_every(&id, every)?;
        self.changed();
        Ok(())
    }

    /// The connector as one project has it: on or off, and its project settings.
    pub fn project(&self, id: String, project_id: String) -> Result<ConnectorProjectInfo, CoreError> {
        let installed = self.connectors.get(&id)?;
        let chosen = installed.saved.projects.get(&project_id).cloned().unwrap_or_default();
        Ok(ConnectorProjectInfo {
            enabled: chosen.enabled,
            values: values(&installed.manifest.project_settings, &chosen.settings, &chosen.secrets),
        })
    }

    /// Runs it now, whatever its mode. Refused when another process runs connectors.
    pub fn run_now(&self, id: String) -> Result<(), CoreError> {
        let installed = self.connectors.get(&id)?;
        let missing = missing(&installed);
        if !missing.is_empty() {
            return Err(CoreError::invalid(format!("{} needs {} first.", installed.manifest.name, missing.join(", "))));
        }
        match lock(&self.scheduler).as_ref() {
            Some(scheduler) => {
                scheduler.run_now(&id);
                Ok(())
            }
            None => Err(CoreError::invalid("Connectors run in `openboard connector serve` now, not in the app.")),
        }
    }

    /// Stops its run (an `always` connector starts again after a pause while it's on).
    pub fn stop_run(&self, id: String) {
        if let Some(scheduler) = lock(&self.scheduler).as_ref() {
            scheduler.stop_run(&id);
        }
    }

    /// Validate. Blocks for up to a minute: call it off the main thread.
    pub fn check(&self, id: String) -> Result<ConnectorAnswer, CoreError> {
        let outcome = self.ask(&id, &Call::Check)?;
        let answer = outcome.answer.unwrap_or(Value::Null);
        let ok = answer.get("ok").and_then(Value::as_bool).unwrap_or(false) && outcome.error.is_empty();
        let message = answer
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|message| !message.is_empty())
            .unwrap_or_else(|| if ok { "Connected.".into() } else { outcome.error.clone() });
        Ok(ConnectorAnswer {
            ok,
            message: if message.is_empty() { "It didn't answer.".into() } else { message },
            setting: outcome.setting,
        })
    }

    /// The choices of an `options_from` menu. Blocks for up to a minute.
    pub fn options(&self, id: String, name: String) -> Result<Vec<ConnectorOption>, CoreError> {
        let outcome = self.ask(&id, &Call::Options(name))?;
        if !outcome.error.is_empty() {
            return Err(CoreError::invalid(outcome.error));
        }
        let listed = outcome.answer.as_ref().and_then(|answer| answer.get("options")).and_then(Value::as_array);
        Ok(listed
            .into_iter()
            .flatten()
            .filter_map(|option| match option {
                Value::String(value) => Some(ConnectorOption { value: value.clone(), label: value.clone() }),
                Value::Object(fields) => {
                    let value = fields.get("value").and_then(Value::as_str)?.to_string();
                    let label = fields.get("label").and_then(Value::as_str).unwrap_or(&value).to_string();
                    Some(ConnectorOption { value, label })
                }
                _ => None,
            })
            .collect())
    }

    /// Runs one of its actions, with the chosen file or folder. Blocks until it ends.
    pub fn run_action(&self, id: String, action: String, input: Option<String>) -> Result<ConnectorAnswer, CoreError> {
        let call = Call::Action { id: action, input: input.map(Into::into) };
        let live = Arc::clone(&self.live);
        let started = id.clone();
        {
            let mut live = lock(&live);
            live.running.insert(started.clone(), (String::new(), None));
            live.generation += 1;
        }
        let outcome = self.connectors.call(&id, &call, &self.setting()?, None, None, |line| {
            if let Some(status) = line.get("status").and_then(Value::as_str) {
                let mut live = lock(&live);
                live.running.entry(started.clone()).or_default().0 = status.to_string();
                live.generation += 1;
            }
        });
        {
            let mut live = lock(&live);
            live.running.remove(&id);
            live.generation += 1;
        }
        let outcome = outcome?;
        let ok = outcome.exit_code == Some(0) && outcome.error.is_empty();
        Ok(ConnectorAnswer { ok, message: if ok { outcome.status } else { outcome.error }, setting: outcome.setting })
    }

    /// The end of its log.
    pub fn log(&self, id: String) -> Result<String, CoreError> {
        self.connectors.log(&id, 64 * 1024)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Schedule => "schedule",
        Mode::Always => "always",
        Mode::OnChange => "on-change",
        Mode::Manual => "manual",
    }
}

fn field(field: &Field) -> ConnectorField {
    ConnectorField {
        key: field.key.clone(),
        label: field.label.clone(),
        kind: serde_json::to_value(field.kind)
            .ok()
            .and_then(|kind| kind.as_str().map(str::to_string))
            .unwrap_or_default(),
        help: field.help.clone().unwrap_or_default(),
        link: field.link.clone().unwrap_or_default(),
        placeholder: field.placeholder.clone().unwrap_or_default(),
        default_json: field.default.as_ref().map(Value::to_string),
        required: field.required,
        pattern: field.pattern.clone().unwrap_or_default(),
        min: field.min,
        max: field.max,
        options: field.options.clone(),
        options_from: field.options_from.clone().unwrap_or_default(),
    }
}

fn values(fields: &[Field], settings: &serde_json::Map<String, Value>, secrets: &[String]) -> Vec<ConnectorValue> {
    fields
        .iter()
        .map(|field| ConnectorValue {
            key: field.key.clone(),
            value_json: settings.get(&field.key).map(Value::to_string),
            secret_saved: secrets.contains(&field.key),
        })
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::connector::tests::fixture;
    use serde_json::json;

    #[test]
    fn the_hub_lists_configures_and_runs_connectors_for_the_app() {
        let manifest = json!({
            "id": "echo", "name": "Echo", "version": "1.0.0", "run": { "macos": "bin/run", "linux": "bin/run" },
            "mode": "manual", "permissions": ["read"], "check": true, "on_remove": true,
            "settings": [
                { "key": "token", "label": "Token", "type": "secret", "required": true },
                { "key": "repo", "label": "Repo", "type": "choice", "options_from": "repos", "default": "a/b" }
            ],
            "project_settings": [{ "key": "lane", "label": "Lane", "type": "lane" }],
            "actions": [{ "id": "import", "label": "Import…", "input": "file" }, { "id": "send", "label": "Send", "hidden": true }],
            "contract": 1
        });
        let script = "#!/bin/sh\ncat >/dev/null\ncase \"$1\" in\n  run) echo '{\"status\": \"Ran\"}'; echo '{\"question\": {\"title\": \"Send it?\", \"choices\": [{\"action\": \"send\", \"label\": \"Send\"}]}}' ;;\n  check) echo '{\"ok\": true, \"message\": \"Hello\"}' ;;\n  options) echo '{\"options\": [{\"value\": \"o/r\", \"label\": \"o/r (public)\"}, \"x/y\"]}' ;;\n  action) echo '{\"error\": \"Bad file\"}'; exit 1 ;;\n  remove) echo gone >> \"$OPENBOARD_STORE.tidied\"; echo '{\"error\": \"Bucket unreachable\"}'; exit 1 ;;\nesac\n";
        let (source, connectors) = fixture(manifest, script);
        let dir = tempfile_dir();
        let store_path = dir.join("store.sqlite").to_string_lossy().into_owned();
        let store = ProjectStore::open(store_path.clone()).unwrap();
        let project = store.create_project("Web".into()).unwrap();
        let hub = ConnectorHub { connectors, store, store_path, scheduler: Mutex::new(None), live: Arc::default() };

        let proposal = hub.inspect(source.to_string_lossy().into()).unwrap();
        assert_eq!((proposal.installed_version.clone(), proposal.permissions[0].is_new), (None, true));
        let added = hub.add(source.to_string_lossy().into()).unwrap();
        assert_eq!((added.mode.as_str(), added.check, added.actions[0].input.as_str()), ("manual", true, "file"));
        assert_eq!(added.actions.len(), 1, "a hidden action has no button");
        assert_eq!(added.settings[1].default_json.as_deref(), Some("\"a/b\""));
        assert!(!added.permissions[0].is_new);
        let generation = hub.generation();

        hub.set_value("echo".into(), "token".into(), Some("\"s3cret\"".into()), None).unwrap();
        hub.set_value("echo".into(), "lane".into(), Some("\"todo\"".into()), Some(project.id.clone())).unwrap();
        let refused = hub.set_value("echo".into(), "lane".into(), Some("\"Nowhere\"".into()), Some(project.id.clone()));
        assert!(refused.unwrap_err().to_string().contains("no lane 'Nowhere'"));
        hub.set_enabled("echo".into(), true, Some(project.id.clone())).unwrap();
        hub.set_enabled("echo".into(), true, None).unwrap();
        assert!(hub.generation() > generation);
        let info = hub.get("echo".into()).unwrap();
        assert_eq!(info.values[0], ConnectorValue { key: "token".into(), value_json: None, secret_saved: true });
        assert_eq!((info.projects.clone(), info.attention.as_str()), (vec![project.id.clone()], ""));
        let on = hub.project("echo".into(), project.id.clone()).unwrap();
        assert_eq!((on.enabled, on.values[0].value_json.as_deref()), (true, Some("\"todo\"")));

        assert_eq!(
            hub.check("echo".into()).unwrap(),
            ConnectorAnswer { ok: true, message: "Hello".into(), setting: String::new() }
        );
        let options = hub.options("echo".into(), "repos".into()).unwrap();
        assert_eq!(options[0], ConnectorOption { value: "o/r".into(), label: "o/r (public)".into() });
        assert_eq!(options[1].label, "x/y");
        let action = hub.run_action("echo".into(), "import".into(), Some("/tmp/x".into())).unwrap();
        assert_eq!((action.ok, action.message.as_str()), (false, "Bad file"));
        assert_eq!(hub.get("echo".into()).unwrap().attention, "Bad file");
        assert!(hub.run_now("echo".into()).is_err(), "no scheduler yet");

        assert!(hub.start());
        hub.run_now("echo".into()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while hub.get("echo".into()).unwrap().last_run.map(|run| run.status) != Some("Ran".into()) {
            assert!(std::time::Instant::now() < deadline, "the run never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
        let asked = hub.get("echo".into()).unwrap();
        assert_eq!(asked.attention, "Send it?");
        assert_eq!(asked.question.unwrap().choices[0].action, "send");
        assert!(hub.log("echo".into()).unwrap().contains("--- exit 0 ---"));
        hub.stop();

        hub.set_value("echo".into(), "token".into(), None, None).unwrap();
        assert_eq!(hub.get("echo".into()).unwrap().attention, "Needs Token.");
        hub.set_value("echo".into(), "token".into(), Some("\"again\"".into()), None).unwrap();

        // Reset: back to just added, and what it kept in the store goes too.
        let keep = |hub: &ConnectorHub| {
            let set = HashMap::from([("position".to_string(), "3".to_string()), ("sent".into(), "true".into())]);
            hub.store.set_connector_state("echo".into(), set, Vec::new(), false).unwrap();
        };
        keep(&hub);
        let tidied = dir.join("store.sqlite.tidied");
        assert!(added.on_remove);
        assert_eq!(hub.reset("echo".into()).unwrap(), "Bucket unreachable", "it tidied up first, and said how it went");
        assert_eq!(std::fs::read_to_string(&tidied).unwrap(), "gone\n");
        let reset = hub.get("echo".into()).unwrap();
        assert!(!reset.enabled && reset.last_run.is_none() && reset.projects.is_empty());
        assert!(!reset.values[0].secret_saved && reset.values[1].value_json.is_none());
        assert_eq!((reset.attention.as_str(), reset.missing.len()), ("", 1), "off, and needs its token again");
        assert!(!reset.permissions[0].is_new, "what was agreed to stays");
        assert!(hub.store.connector_state("echo".into()).unwrap().is_empty());
        assert!(hub.log("echo".into()).unwrap().contains("--- exit 0 ---"), "the log stays");

        keep(&hub);
        assert_eq!(
            hub.remove("echo".into()).unwrap(),
            "",
            "without its token it can't reach anything, so it isn't asked"
        );
        assert_eq!(std::fs::read_to_string(&tidied).unwrap(), "gone\n");
        assert!(hub.list().unwrap().is_empty());
        assert!(hub.store.connector_state("echo".into()).unwrap().is_empty(), "a new install starts afresh");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_in_memory_store_runs_no_connectors_and_writes_no_folder() {
        let store = ProjectStore::open(crate::store::IN_MEMORY.into()).unwrap();
        let hub = ConnectorHub::new(store, crate::store::IN_MEMORY.into());
        assert!(!hub.start());
        assert!(hub.connectors.root().starts_with(std::env::temp_dir()));
        assert!(!hub.connectors.root().exists());
        assert!(hub.list().unwrap().is_empty());
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("openboard-hub-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
