//! `openboard connector …`: add, configure, run, and remove connectors without the app.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::runner::{Call, Setting, format_time, helper_path};
use super::{Connectors, FieldKind, Installed, Mode, missing};
use crate::ProjectStore;
use crate::error::CoreError;

pub const USAGE: &str = "openboard connector list | show ID | add FOLDER [--yes] | remove ID --yes | reset ID --yes
  | set ID KEY [VALUE] [--project P] [--secret] [--unset] | enable ID [--project P] | disable ID [--project P]
  | every ID DURATION|CRON|default | run ID [--check | --options NAME | --action ID [--input PATH]] [--timeout 60]
  | log ID [--bytes N] | serve";

/// Arguments split into words and `--options` (flags have no value).
struct Words {
    words: Vec<String>,
    options: HashMap<String, String>,
}

impl Words {
    fn parse(args: &[String]) -> Result<Words, CoreError> {
        const FLAGS: [&str; 5] = ["yes", "secret", "unset", "check", "follow"];
        let (mut words, mut options) = (Vec::new(), HashMap::new());
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.strip_prefix("--") {
                Some(name) if FLAGS.contains(&name) => {
                    options.insert(name.to_string(), String::new());
                }
                Some(name) => {
                    let value = args.next().ok_or_else(|| CoreError::invalid(format!("--{name} needs a value.")))?;
                    options.insert(name.to_string(), value.clone());
                }
                None => words.push(arg.clone()),
            }
        }
        Ok(Words { words, options })
    }

    fn word(&self, index: usize, what: &str) -> Result<&str, CoreError> {
        self.words
            .get(index)
            .map(String::as_str)
            .ok_or_else(|| CoreError::invalid(format!("Which {what}? Usage: {USAGE}")))
    }

    fn flag(&self, name: &str) -> bool {
        self.options.contains_key(name)
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options.get(name).map(String::as_str)
    }

    /// Refuses options the subcommand doesn't take, so a typo isn't ignored.
    fn only(&self, allowed: &[&str]) -> Result<(), CoreError> {
        match self.options.keys().find(|name| !allowed.contains(&name.as_str())) {
            Some(name) => Err(CoreError::invalid(format!("Unexpected --{name}. Usage: {USAGE}"))),
            None => Ok(()),
        }
    }
}

/// Runs `openboard connector …` and returns what to print.
pub fn run(store: &Arc<ProjectStore>, store_path: &str, args: &[String]) -> Result<Value, CoreError> {
    let connectors = Connectors::for_store(store_path);
    let words = Words::parse(args)?;
    let sub = words.word(0, "connector command")?.to_string();
    match sub.as_str() {
        "list" => {
            words.only(&[])?;
            Ok(json!(connectors.list()?.iter().map(|installed| summary(installed, store)).collect::<Vec<_>>()))
        }
        "show" => {
            words.only(&[])?;
            Ok(details(&connectors.get(words.word(1, "connector")?)?, store))
        }
        "add" => {
            words.only(&["yes"])?;
            let folder = Path::new(words.word(1, "folder")?);
            let proposal = connectors.inspect(folder)?;
            let permissions: Vec<Value> = proposal
                .manifest
                .permissions
                .iter()
                .map(|permission| {
                    json!({ "permission": permission.as_str(), "means": permission.description(),
                    "new": proposal.new_permissions.contains(permission) })
                })
                .collect();
            if !words.flag("yes") {
                let asked = json!({ "id": proposal.manifest.id, "name": proposal.manifest.name,
                    "version": proposal.manifest.version, "installed": proposal.installed,
                    "author": proposal.manifest.author, "homepage": proposal.manifest.homepage,
                    "permissions": permissions });
                return Err(CoreError::invalid(format!(
                    "{}\n{} runs a program as you. Check what it asks for, then run `openboard connector add {} --yes`.",
                    serde_json::to_string_pretty(&asked).unwrap_or_default(),
                    proposal.manifest.name,
                    folder.display()
                )));
            }
            Ok(details(&connectors.add(folder)?, store))
        }
        "remove" => {
            words.only(&["yes"])?;
            let id = words.word(1, "connector")?;
            let installed = connectors.get(id)?;
            if !words.flag("yes") {
                return Err(CoreError::invalid(format!(
                    "Removing {} deletes its settings and saved secrets. Run `openboard connector remove {id} --yes` to confirm.",
                    installed.manifest.name
                )));
            }
            let untidy = connectors.tidy_up(id, &setting(store, store_path)?);
            connectors.remove(id)?;
            store.set_connector_state(id.to_string(), HashMap::new(), Vec::new(), true)?;
            let mut answer = json!({ "removed": id });
            if !untidy.is_empty() {
                answer["tidy_up_error"] = json!(untidy);
            }
            Ok(answer)
        }
        "reset" => {
            words.only(&["yes"])?;
            let id = words.word(1, "connector")?;
            let installed = connectors.get(id)?;
            if !words.flag("yes") {
                return Err(CoreError::invalid(format!(
                    "Resetting {} deletes its settings, saved secrets, and what it keeps on this device (its place in the change feed), and turns it off. Run `openboard connector reset {id} --yes` to confirm.",
                    installed.manifest.name
                )));
            }
            let untidy = connectors.tidy_up(id, &setting(store, store_path)?);
            connectors.reset(id)?;
            store.set_connector_state(id.to_string(), HashMap::new(), Vec::new(), true)?;
            let mut answer = details(&connectors.get(id)?, store);
            if !untidy.is_empty() {
                answer["tidy_up_error"] = json!(untidy);
            }
            Ok(answer)
        }
        "set" => {
            words.only(&["project", "secret", "unset"])?;
            let id = words.word(1, "connector")?;
            let key = words.word(2, "setting")?;
            let project = words.option("project").map(|key| project_id(store, key)).transpose()?;
            let installed = connectors.get(id)?;
            let secret =
                installed.manifest.field(key, project.is_some()).is_some_and(|field| field.kind == FieldKind::Secret);
            let value = if words.flag("unset") {
                None
            } else if words.flag("secret") || (secret && words.words.len() == 3) {
                if !secret {
                    return Err(CoreError::invalid(format!("'{key}' isn't a secret; give its value after it.")));
                }
                // Read from stdin, so it isn't in the shell's history or the process list.
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text)?;
                Some(Value::String(text.trim_end_matches(['\n', '\r']).to_string()))
            } else {
                let value =
                    words.words.get(3..).filter(|rest| !rest.is_empty()).ok_or_else(|| {
                        CoreError::invalid(format!("Give a value for '{key}', or --unset to clear it."))
                    })?;
                Some(Value::String(value.join(" ")))
            };
            connectors.set(id, key, value, project.as_deref())?;
            if secret && let Some(file) = connectors.secrets_in_file(id) {
                eprintln!(
                    "No Secret Service was found, so {id}'s secrets are kept in {}, a plain file only you can read. Install and start a keyring (GNOME Keyring, KWallet) and set them again to move them there.",
                    file.display()
                );
            }
            Ok(details(&connectors.get(id)?, store))
        }
        "enable" | "disable" => {
            words.only(&["project"])?;
            let id = words.word(1, "connector")?;
            let project = words.option("project").map(|key| project_id(store, key)).transpose()?;
            connectors.set_enabled(id, sub == "enable", project.as_deref())?;
            Ok(details(&connectors.get(id)?, store))
        }
        "every" => {
            words.only(&[])?;
            let id = words.word(1, "connector")?;
            let every = words.word(2, "duration, cron line in quotes, or default")?;
            connectors.set_every(id, (every != "default").then(|| every.to_string()))?;
            Ok(details(&connectors.get(id)?, store))
        }
        "run" => {
            words.only(&["check", "options", "action", "input", "timeout"])?;
            let id = words.word(1, "connector")?;
            let call = match (words.flag("check"), words.option("options"), words.option("action")) {
                (true, None, None) => Call::Check,
                (false, Some(name), None) => Call::Options(name.to_string()),
                (false, None, Some(action)) => {
                    let input = words.option("input").map(|path| {
                        std::path::absolute(path).map_err(|_| CoreError::invalid(format!("'{path}' isn't a path.")))
                    });
                    Call::Action { id: action.to_string(), input: input.transpose()? }
                }
                (false, None, None) => Call::Run,
                _ => return Err(CoreError::invalid("Give one of --check, --options, or --action.")),
            };
            let limit = match words.option("timeout") {
                Some(seconds) => Some(Duration::from_secs(
                    seconds.parse().map_err(|_| CoreError::invalid("--timeout takes seconds."))?,
                )),
                // Questions get an answer within a minute; runs and actions take what they take.
                None if matches!(call, Call::Check | Call::Options(_)) => Some(Duration::from_secs(60)),
                None => None,
            };
            let setting = setting(store, store_path)?;
            let outcome = connectors.call(id, &call, &setting, limit, None, |line| {
                if let Some(status) = line.get("status").and_then(Value::as_str) {
                    eprintln!("{status}");
                }
            })?;
            let mut answer = json!({ "connector": id, "exit_code": outcome.exit_code, "status": outcome.status });
            if !outcome.error.is_empty() {
                answer["error"] = json!(outcome.error);
            }
            if !outcome.setting.is_empty() {
                answer["setting"] = json!(outcome.setting);
            }
            if let Some(reply) = outcome.answer {
                answer["answer"] = reply;
            }
            if let Some(question) = outcome.question {
                answer["question"] = json!(question);
            }
            if outcome.exit_code == Some(0) {
                Ok(answer)
            } else {
                Err(CoreError::invalid(serde_json::to_string_pretty(&answer).unwrap_or_default()))
            }
        }
        "log" => {
            words.only(&["bytes"])?;
            let bytes = words
                .option("bytes")
                .map_or(Ok(16_384), str::parse)
                .map_err(|_| CoreError::invalid("--bytes takes a number."))?;
            Ok(Value::String(connectors.log(words.word(1, "connector")?, bytes)?))
        }
        "serve" => {
            words.only(&[])?;
            serve(store, store_path, connectors)
        }
        other => Err(CoreError::invalid(format!("Unknown connector command '{other}'. Usage: {USAGE}"))),
    }
}

/// Runs the turned-on connectors by their mode until the process is stopped, printing what happens
/// as JSON lines: for a computer without the app, or a server.
fn serve(store: &Arc<ProjectStore>, store_path: &str, connectors: Connectors) -> Result<Value, CoreError> {
    use super::scheduler::{Event, Scheduler, Timing};
    let print = |value: Value| println!("{value}");
    let scheduler = Scheduler::start(
        connectors.clone(),
        Arc::clone(store),
        store_path.to_string(),
        helper_path(),
        Timing::default(),
        move |event| match event {
            Event::Started { id } => print(json!({ "connector": id, "event": "started" })),
            Event::Line { id, line } => print(json!({ "connector": id, "event": "line", "line": line })),
            Event::Ended { id, outcome: Ok(outcome) } => print(json!({ "connector": id, "event": "ended",
                "exit_code": outcome.exit_code, "status": outcome.status, "error": outcome.error })),
            Event::Ended { id, outcome: Err(error) } => {
                print(json!({ "connector": id, "event": "ended", "error": error }))
            }
        },
    )?;
    eprintln!("Running connectors from {}. Stop with Ctrl-C.", connectors.root().display());
    loop {
        std::thread::sleep(Duration::from_secs(3600));
        scheduler.poke();
    }
}

/// The projects a run may be on for, and where it calls back.
pub fn setting(store: &ProjectStore, store_path: &str) -> Result<Setting, CoreError> {
    let projects = store.projects(false)?.into_iter().map(|project| (project.id, project.key)).collect();
    Ok(Setting { helper: helper_path(), store_path: store_path.to_string(), projects })
}

fn project_id(store: &ProjectStore, key: &str) -> Result<String, CoreError> {
    store
        .projects(true)?
        .into_iter()
        .find(|project| project.key.eq_ignore_ascii_case(key.trim()) || project.name.eq_ignore_ascii_case(key.trim()))
        .map(|project| project.id)
        .ok_or_else(|| CoreError::invalid(format!("No project '{key}'.")))
}

fn every(installed: &Installed) -> Option<String> {
    (installed.manifest.mode == Mode::Schedule)
        .then(|| installed.saved.every.clone().or(installed.manifest.every.clone()))
        .flatten()
}

fn last_run(installed: &Installed) -> Value {
    installed.last_run.as_ref().map_or(Value::Null, |run| {
        json!({ "call": run.call, "started": format_time(run.started_at), "seconds": (run.ended_at - run.started_at) as f64 / 1000.0,
            "exit_code": run.exit_code, "status": run.status, "error": run.error, "setting": run.setting,
            "question": run.question })
    })
}

fn summary(installed: &Installed, _store: &ProjectStore) -> Value {
    json!({
        "id": installed.manifest.id, "name": installed.manifest.name, "version": installed.manifest.version,
        "mode": installed.manifest.mode, "every": every(installed), "enabled": installed.saved.enabled,
        "next_run": super::next_run(installed).map(format_time),
        "missing": missing(installed), "last_run": last_run(installed),
    })
}

/// Everything about one connector, its secrets shown only as saved.
fn details(installed: &Installed, store: &ProjectStore) -> Value {
    let fields = |fields: &[super::manifest::Field], settings: &serde_json::Map<String, Value>, secrets: &[String]| {
        fields
            .iter()
            .map(|field| {
                let value = if field.kind == FieldKind::Secret {
                    json!(if secrets.contains(&field.key) { "saved" } else { "" })
                } else {
                    settings.get(&field.key).cloned().or(field.default.clone()).unwrap_or(Value::Null)
                };
                json!({ "key": field.key, "label": field.label, "type": field.kind, "required": field.required, "value": value })
            })
            .collect::<Vec<_>>()
    };
    let keys: HashMap<String, String> =
        store.projects(true).unwrap_or_default().into_iter().map(|project| (project.id, project.key)).collect();
    let projects: Vec<Value> = installed
        .saved
        .projects
        .iter()
        .map(|(id, chosen)| {
            json!({ "project": keys.get(id).cloned().unwrap_or_else(|| id.clone()), "enabled": chosen.enabled,
                "settings": fields(&installed.manifest.project_settings, &chosen.settings, &chosen.secrets) })
        })
        .collect();
    let mut value = summary(installed, store);
    value["author"] = json!(installed.manifest.author);
    value["homepage"] = json!(installed.manifest.homepage);
    value["permissions"] =
        json!(installed.saved.granted.iter().map(|permission| permission.as_str()).collect::<Vec<_>>());
    value["check"] = json!(installed.manifest.check);
    value["on_remove"] = json!(installed.manifest.on_remove);
    value["settings"] =
        json!(fields(&installed.manifest.settings, &installed.saved.settings, &installed.saved.secrets));
    value["projects"] = json!(projects);
    value["actions"] = json!(installed.manifest.actions);
    value["folder"] = json!(installed.folder);
    value
}
