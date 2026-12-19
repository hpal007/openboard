//! `connector.json`: what a connector is, how it runs, what it may do, and the settings it asks for.
//! Read and checked before anything of the connector runs (the formats are in `CONNECTORS.md`).

use super::schedule::Schedule;
use std::collections::HashSet;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::CoreError;

/// The newest manifest contract this OpenBoard knows. A connector asking for a newer one is refused.
pub const CONTRACT: u32 = 1;

/// The fastest a `schedule` connector may run.
const MIN_EVERY_SECONDS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    pub run: Run,
    pub mode: Mode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<String>,
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub check: bool,
    /// Runs `<program> remove` before the connector is removed or reset, to tidy up outside
    /// OpenBoard (S3 Sync takes this device out of the bucket's list).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_remove: bool,
    #[serde(default)]
    pub settings: Vec<Field>,
    #[serde(default)]
    pub project_settings: Vec<Field>,
    #[serde(default)]
    pub actions: Vec<Action>,
    pub contract: u32,
}

/// The program to start on each platform, a path inside the connector's folder.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Run {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<String>,
}

impl Run {
    /// The program for the platform this runs on.
    pub fn here(&self) -> Option<&str> {
        let path = if cfg!(target_os = "macos") {
            &self.macos
        } else if cfg!(windows) {
            &self.windows
        } else {
            &self.linux
        };
        path.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Every `every` (a duration or a cron line), or less often if the user says so.
    Schedule,
    /// Kept running while the app is open, restarted after a crash.
    Always,
    /// Shortly after the board changes.
    OnChange,
    /// Only from its actions or Run Now.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    /// Read projects, work items, History, and the change feed.
    Read,
    /// Change work items and the links between them.
    WriteTasks,
    /// Tie work items to outside items.
    Links,
    /// Create and edit projects, lanes, labels, and modules.
    Create,
    /// Delete work items for good.
    Delete,
    /// Apply changes from another device (sync).
    Apply,
    /// Reach the network. Shown to the person; the app can't hold a program to it.
    Network,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Permission::Read => "read",
            Permission::WriteTasks => "write-tasks",
            Permission::Links => "links",
            Permission::Create => "create",
            Permission::Delete => "delete",
            Permission::Apply => "apply",
            Permission::Network => "network",
        }
    }

    /// What the app shows when it asks.
    pub fn description(self) -> &'static str {
        match self {
            Permission::Read => "Read projects, work items, and their history",
            Permission::WriteTasks => "Create and change work items",
            Permission::Links => "Tie work items to items outside OpenBoard",
            Permission::Create => "Create and edit projects, lanes, labels, and modules",
            Permission::Delete => "Delete work items for good",
            Permission::Apply => "Apply changes from other devices",
            Permission::Network => "Use the network",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default)]
    pub required: bool,
    /// Checked by the apps' forms; the core leaves it to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Choices the connector looks up itself: the app runs it with `options <name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_from: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldKind {
    Text,
    Secret,
    Url,
    Number,
    Toggle,
    Choice,
    List,
    Folder,
    File,
    Duration,
    Project,
    Lane,
    Label,
    Module,
    Mapping,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<ActionInput>,
    /// No button of its own: it answers a question a run asked (or `--action`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionInput {
    File,
    Folder,
}

fn invalid(message: impl std::fmt::Display) -> CoreError {
    CoreError::invalid(format!("connector.json: {message}"))
}

impl Manifest {
    /// Reads and checks `connector.json` in `folder`, including that its program is there.
    pub fn read(folder: &Path) -> Result<Manifest, CoreError> {
        let path = folder.join("connector.json");
        let text = std::fs::read_to_string(&path)
            .map_err(|_| CoreError::invalid(format!("No connector.json in {}.", folder.display())))?;
        let manifest = Manifest::parse(&text)?;
        manifest.program(folder)?;
        Ok(manifest)
    }

    /// Parses and checks a manifest's text, without looking at the folder.
    pub fn parse(text: &str) -> Result<Manifest, CoreError> {
        // The contract first, so a newer manifest gets that answer rather than a field error.
        let raw: Value = serde_json::from_str(text).map_err(|error| invalid(format!("not JSON ({error})")))?;
        match raw.get("contract").and_then(Value::as_u64) {
            Some(contract) if contract > u64::from(CONTRACT) => {
                return Err(invalid(format!(
                    "it needs a newer OpenBoard (contract {contract}; this one knows {CONTRACT})"
                )));
            }
            Some(0) | None => return Err(invalid(format!("'contract' is required, now {CONTRACT}"))),
            Some(_) => {}
        }
        let manifest: Manifest = serde_json::from_value(raw).map_err(invalid)?;
        manifest.check()?;
        Ok(manifest)
    }

    fn check(&self) -> Result<(), CoreError> {
        if !is_connector_id(&self.id) {
            return Err(invalid(format!(
                "'{}' is not a connector id: 2 to 32 lowercase letters, digits, or '-', starting with a letter or digit",
                self.id
            )));
        }
        if self.name.trim().is_empty() {
            return Err(invalid("'name' is required"));
        }
        if !is_semver(&self.version) {
            return Err(invalid(format!("'{}' is not a version like 1.2.0", self.version)));
        }
        for path in [&self.run.macos, &self.run.linux, &self.run.windows].into_iter().flatten() {
            if !is_inside(path) {
                return Err(invalid(format!("'{path}' must be a path inside the connector's folder")));
            }
        }
        if self.run.macos.is_none() && self.run.linux.is_none() && self.run.windows.is_none() {
            return Err(invalid("'run' names no program"));
        }
        match (self.mode, &self.every) {
            (Mode::Schedule, None) => {
                return Err(invalid(
                    "a 'schedule' connector says how often in 'every', like \"5m\" or \"0 9 * * 1-5\"",
                ));
            }
            (_, Some(every)) => match Schedule::parse(every) {
                Ok(Schedule::Every(seconds)) if seconds < MIN_EVERY_SECONDS => {
                    return Err(invalid("'every' is at least 1m"));
                }
                Ok(_) => {}
                Err(message) => return Err(invalid(message)),
            },
            _ => {}
        }
        if self.permissions.is_empty() {
            return Err(invalid("'permissions' lists what it needs, at least \"read\""));
        }
        check_fields(&self.settings, "settings")?;
        check_fields(&self.project_settings, "project_settings")?;
        let mut ids = HashSet::new();
        for action in &self.actions {
            if !is_key(&action.id, '-') || action.label.trim().is_empty() {
                return Err(invalid(format!("action '{}' needs an id (letters, digits, '-') and a label", action.id)));
            }
            if !ids.insert(&action.id) {
                return Err(invalid(format!("two actions are called '{}'", action.id)));
            }
        }
        Ok(())
    }

    /// The program to start here, checked to be a file inside `folder` (links can't lead out of it).
    pub fn program(&self, folder: &Path) -> Result<std::path::PathBuf, CoreError> {
        let relative = self
            .run
            .here()
            .ok_or_else(|| CoreError::invalid(format!("{} has no program for this platform.", self.name)))?;
        let path = folder.join(relative);
        let (Ok(real), Ok(base)) = (path.canonicalize(), folder.canonicalize()) else {
            return Err(CoreError::invalid(format!("{} is missing its program, {relative}.", self.name)));
        };
        if !real.starts_with(&base) || !real.is_file() {
            return Err(CoreError::invalid(format!(
                "{}'s program, {relative}, isn't a file inside its folder.",
                self.name
            )));
        }
        Ok(real)
    }

    /// When a `schedule` connector runs, as its manifest says.
    pub fn schedule(&self) -> Option<Schedule> {
        self.every.as_deref().and_then(|every| Schedule::parse(every).ok())
    }

    pub fn has(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    pub fn field(&self, key: &str, project: bool) -> Option<&Field> {
        let fields = if project { &self.project_settings } else { &self.settings };
        fields.iter().find(|field| field.key == key)
    }
}

fn check_fields(fields: &[Field], list: &str) -> Result<(), CoreError> {
    let mut keys = HashSet::new();
    for field in fields {
        if !is_key(&field.key, '_') {
            return Err(invalid(format!("{list}: '{}' is not a key (letters, digits, '_')", field.key)));
        }
        if !keys.insert(&field.key) {
            return Err(invalid(format!("{list}: two fields are called '{}'", field.key)));
        }
        if field.label.trim().is_empty() {
            return Err(invalid(format!("{list}: '{}' needs a label", field.key)));
        }
        let looked_up = field.options_from.as_deref().is_some_and(|name| !name.trim().is_empty());
        match field.kind {
            FieldKind::Choice if field.options.is_empty() && !looked_up => {
                return Err(invalid(format!("{list}: choice '{}' needs 'options' or 'options_from'", field.key)));
            }
            FieldKind::Mapping if !looked_up => {
                return Err(invalid(format!("{list}: mapping '{}' needs 'options_from'", field.key)));
            }
            _ => {}
        }
        if let (Some(min), Some(max)) = (field.min, field.max)
            && min > max
        {
            return Err(invalid(format!("{list}: '{}' has min above max", field.key)));
        }
    }
    Ok(())
}

pub fn is_connector_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=32).contains(&bytes.len())
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn is_key(key: &str, extra: char) -> bool {
    !key.is_empty() && key.len() <= 64 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == extra)
}

fn is_semver(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// A relative path that stays inside its folder: no root, no `..`.
fn is_inside(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty()
        && path.components().all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// `30s`, `5m`, `1h`, `2d` in seconds.
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim();
    let unit = text.chars().last()?;
    let number: u64 = text[..text.len() - unit.len_utf8()].parse().ok()?;
    let scale = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86_400,
        _ => return None,
    };
    number.checked_mul(scale).filter(|seconds| *seconds > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn sample() -> Value {
        json!({
            "id": "github", "name": "GitHub Issues", "version": "0.1.0",
            "run": { "macos": "bin/run", "linux": "bin/run", "windows": "bin/run.exe" },
            "mode": "schedule", "every": "5m", "permissions": ["read", "write-tasks", "links", "network"],
            "check": true,
            "settings": [{ "key": "token", "label": "Token", "type": "secret", "required": true }],
            "project_settings": [
                { "key": "repo", "label": "Repository", "type": "text", "required": true },
                { "key": "direction", "label": "Direction", "type": "choice", "options": ["Both ways", "Only bring in"] }
            ],
            "actions": [{ "id": "import", "label": "Import File…", "input": "file" }],
            "contract": 1
        })
    }

    fn with(change: impl FnOnce(&mut Value)) -> Result<Manifest, CoreError> {
        let mut value = sample();
        change(&mut value);
        Manifest::parse(&value.to_string())
    }

    #[test]
    fn the_sample_connectors_are_valid() {
        let manifest = Manifest::parse(include_str!("../../../samples/connector/inbox/connector.json")).unwrap();
        assert_eq!((manifest.id.as_str(), manifest.mode), ("inbox", Mode::Schedule));
        assert!(
            manifest.program(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../samples/connector/inbox"))).is_ok()
        );
        let sync = Manifest::parse(include_str!("../../../samples/connector/s3/connector.json")).unwrap();
        assert_eq!((sync.id.as_str(), sync.settings.len()), ("s3", 8));
        assert!(sync.program(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../samples/connector/s3"))).is_ok());
    }

    #[test]
    fn a_manifest_is_read_and_checked() {
        let manifest = with(|_| {}).unwrap();
        assert_eq!((manifest.mode, manifest.schedule()), (Mode::Schedule, Some(Schedule::Every(300))));
        assert!(manifest.has(Permission::Links) && !manifest.has(Permission::Delete));
        assert_eq!(manifest.field("repo", true).unwrap().kind, FieldKind::Text);
        assert!(manifest.field("repo", false).is_none());

        type Change = Box<dyn FnOnce(&mut Value)>;
        let refused: [(&str, Change); 15] = [
            ("newer OpenBoard", Box::new(|v| v["contract"] = json!(2))),
            ("'contract' is required", Box::new(|v| v["contract"] = json!(0))),
            ("not a connector id", Box::new(|v| v["id"] = json!("GitHub"))),
            ("not a version", Box::new(|v| v["version"] = json!("1.0"))),
            ("inside the connector's folder", Box::new(|v| v["run"]["linux"] = json!("../evil"))),
            ("inside the connector's folder", Box::new(|v| v["run"]["macos"] = json!("/usr/bin/true"))),
            ("names no program", Box::new(|v| v["run"] = json!({}))),
            ("at least 1m", Box::new(|v| v["every"] = json!("30s"))),
            ("not a valid hour", Box::new(|v| v["every"] = json!("0 25 * * *"))),
            (
                "how often",
                Box::new(|v| {
                    v.as_object_mut().unwrap().remove("every");
                }),
            ),
            ("at least \"read\"", Box::new(|v| v["permissions"] = json!([]))),
            ("unknown variant", Box::new(|v| v["permissions"] = json!(["everything"]))),
            (
                "two fields",
                Box::new(
                    |v| v["settings"] = json!([{ "key": "a", "label": "A", "type": "text" }, { "key": "a", "label": "B", "type": "text" }]),
                ),
            ),
            ("needs 'options'", Box::new(|v| v["project_settings"][1]["options"] = json!([]))),
            (
                "two actions",
                Box::new(|v| v["actions"] = json!([{ "id": "go", "label": "Go" }, { "id": "go", "label": "Again" }])),
            ),
        ];
        for (expected, change) in refused {
            let error = with(change).unwrap_err().to_string();
            assert!(error.contains(expected), "{expected}: {error}");
        }
        // `every` may be a cron line.
        assert!(with(|v| v["every"] = json!("0 9 * * mon-fri")).unwrap().schedule().unwrap().is_cron());
        // A manual connector needs no `every`; a field may look its choices up.
        with(|v| {
            v["mode"] = json!("manual");
            v.as_object_mut().unwrap().remove("every");
            v["project_settings"][1] =
                json!({ "key": "map", "label": "Statuses", "type": "mapping", "options_from": "statuses" });
        })
        .unwrap();
    }

    #[test]
    fn durations_and_ids() {
        assert_eq!(
            ["30s", "5m", "1h", "2d", "5", "m", "0m", "-1m", "1w"].map(parse_duration),
            [Some(30), Some(300), Some(3600), Some(172_800), None, None, None, None, None]
        );
        assert!(is_connector_id("github") && is_connector_id("my-sync2"));
        assert!(!is_connector_id("g") && !is_connector_id("-x") && !is_connector_id("Git") && !is_connector_id("a_b"));
        assert!(is_semver("1.2.3") && is_semver("0.1.0-beta.1") && !is_semver("1.2") && !is_semver("v1.2.3"));
    }
}
