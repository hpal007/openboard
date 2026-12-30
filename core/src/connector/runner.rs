//! Runs a connector's program once: `run`, `check`, `options <name>`, or `action <id> [path]`.
//! Settings (secrets included) go in on stdin as one JSON object; stdout lines that are JSON objects
//! carry status, progress, errors, and answers; everything else, and all of stderr, goes to its log
//! with secret values masked.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Connectors, LastRun, OURS, missing};
use crate::error::CoreError;

/// The log keeps about this much, dropping its oldest lines.
const LOG_LIMIT: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Run,
    Check,
    /// Before a remove or reset, for a manifest with `on_remove`.
    Remove,
    Options(String),
    Action {
        id: String,
        input: Option<PathBuf>,
    },
}

impl Call {
    fn words(&self) -> Vec<String> {
        match self {
            Call::Run => vec!["run".into()],
            Call::Check => vec!["check".into()],
            Call::Remove => vec!["remove".into()],
            Call::Options(name) => vec!["options".into(), name.clone()],
            Call::Action { id, input } => {
                let mut words = vec!["action".into(), id.clone()];
                words.extend(input.iter().map(|path| path.to_string_lossy().into_owned()));
                words
            }
        }
    }

    fn name(&self) -> String {
        self.words()[..self.words().len().min(2)].join(" ")
    }
}

/// Where a run happens: the `openboard` command it can call back, the store, and the projects
/// (id and key) it may be on for.
pub struct Setting {
    pub helper: PathBuf,
    pub store_path: String,
    pub projects: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub exit_code: Option<i32>,
    pub status: String,
    pub error: String,
    pub setting: String,
    pub progress: Option<f64>,
    /// `check`'s `{"ok": …, "message": …}` or `options`' `{"options": […]}`.
    pub answer: Option<Value>,
    /// What a run or action asked the person to choose.
    pub question: Option<super::Question>,
}

impl Connectors {
    /// Before a remove or reset: a connector whose manifest has `on_remove` runs `remove` with its
    /// settings, for at most 30 seconds, to tidy up outside OpenBoard. Only when it has the
    /// settings it needs, since it can't reach anything without them. What went wrong comes back
    /// (empty when nothing did, or nothing ran); it never stops the remove.
    pub fn tidy_up(&self, id: &str, setting: &Setting) -> String {
        let Ok(installed) = self.get(id) else { return String::new() };
        if !installed.manifest.on_remove || !missing(&installed).is_empty() {
            return String::new();
        }
        match self.call(id, &Call::Remove, setting, Some(Duration::from_secs(30)), None, |_| {}) {
            Ok(outcome) => outcome.error,
            Err(error) => error.to_string(),
        }
    }

    /// Runs one call and waits for it, at most `limit`, or until `stop` turns true. `on_line` sees
    /// each status line as it comes (for a progress bar). A `run` or `action` is kept as the last run.
    pub fn call(
        &self,
        id: &str,
        call: &Call,
        setting: &Setting,
        limit: Option<Duration>,
        stop: Option<&AtomicBool>,
        mut on_line: impl FnMut(&Value),
    ) -> Result<Outcome, CoreError> {
        let installed = self.get(id)?;
        let manifest = &installed.manifest;
        match call {
            Call::Check if !manifest.check => {
                return Err(CoreError::invalid(format!("{} has nothing to validate.", manifest.name)));
            }
            Call::Remove if !manifest.on_remove => {
                return Err(CoreError::invalid(format!("{} has nothing to tidy up when removed.", manifest.name)));
            }
            Call::Options(name)
                if !manifest
                    .settings
                    .iter()
                    .chain(&manifest.project_settings)
                    .any(|field| field.options_from.as_deref() == Some(name.as_str())) =>
            {
                return Err(CoreError::invalid(format!("{} has no options called '{name}'.", manifest.name)));
            }
            Call::Action { id: action, input } => {
                let declared = manifest
                    .actions
                    .iter()
                    .find(|declared| declared.id == *action)
                    .ok_or_else(|| CoreError::invalid(format!("{} has no action '{action}'.", manifest.name)))?;
                if declared.input.is_some() != input.is_some() {
                    let what = if declared.input.is_some() { "needs a file or folder" } else { "takes no file" };
                    return Err(CoreError::invalid(format!("{} {what}.", declared.label)));
                }
            }
            Call::Run => {
                let missing = missing(&installed);
                if !missing.is_empty() {
                    return Err(CoreError::invalid(format!("{} needs {} first.", manifest.name, missing.join(", "))));
                }
            }
            _ => {}
        }
        let program = manifest.program(&installed.folder)?;
        let (input, secrets) = self.settings_for_run(&installed, &setting.projects)?;
        let mut log = Log::open(&installed.folder, secrets)?;
        log.line(&format!("--- {} {} ({}) ---", format_time(crate::db::now_millis()), call.name(), manifest.version));

        let started_at = crate::db::now_millis();
        let mut command = Command::new(&program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: scheduled and manual connector runs must not flash a console window.
            command.creation_flags(0x08000000);
        }
        let spawned = command
            .args(call.words())
            .current_dir(&installed.folder)
            .env("OPENBOARD", &setting.helper)
            .env("OPENBOARD_STORE", &setting.store_path)
            .env("OPENBOARD_CONNECTOR", id)
            .env("OPENBOARD_ACTOR", id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => {
                let message = format!("{} couldn't start: {error}", manifest.name);
                log.line(&message);
                self.keep_last_run(id, call, started_at, &Outcome { error: message.clone(), ..Outcome::default() })?;
                return Err(CoreError::invalid(message));
            }
        };
        if let Some(mut stdin) = child.stdin.take() {
            // A program that doesn't read its settings closes the pipe early; that's fine.
            let _ = stdin.write_all(input.to_string().as_bytes());
        }

        let (sender, lines) = mpsc::channel::<(bool, String)>();
        let readers: Vec<_> = [
            child.stdout.take().map(|out| (true, Box::new(out) as Box<dyn std::io::Read + Send>)),
            child.stderr.take().map(|err| (false, Box::new(err) as Box<dyn std::io::Read + Send>)),
        ]
        .into_iter()
        .flatten()
        .map(|(is_stdout, stream)| {
            let sender = sender.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    if sender.send((is_stdout, line)).is_err() {
                        break;
                    }
                }
            })
        })
        .collect();
        drop(sender);

        let deadline = limit.map(|limit| Instant::now() + limit);
        let mut outcome = Outcome::default();
        let mut ended = false;
        let mut stopped = None;
        let mut exited_at: Option<Instant> = None;
        loop {
            match lines.recv_timeout(Duration::from_millis(50)) {
                Ok((true, line)) => match serde_json::from_str::<Value>(&line) {
                    Ok(message @ Value::Object(_)) => {
                        read_message(&message, &mut outcome);
                        on_line(&message);
                        if message.get("error").is_some() {
                            log.line(&line);
                        }
                    }
                    _ => log.line(&line),
                },
                Ok((false, line)) => log.line(&line),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => ended = true,
            }
            if stopped.is_none() {
                if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                    stopped = Some("Stopped.");
                } else if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    stopped = Some("Took too long and was stopped.");
                }
                if stopped.is_some() {
                    let _ = child.kill();
                }
            }
            if exited_at.is_none() && matches!(child.try_wait(), Ok(Some(_))) {
                exited_at = Some(Instant::now());
            }
            // Something it started may hold its output open after it ended; don't wait on that.
            if ended || exited_at.is_some_and(|at| at.elapsed() > Duration::from_secs(1)) {
                break;
            }
        }
        if ended {
            for reader in readers {
                let _ = reader.join();
            }
        }
        let status = child.wait()?;
        outcome.exit_code = if stopped.is_some() { None } else { status.code() };
        if let Some(stopped) = stopped {
            outcome.error = stopped.into();
        } else if outcome.exit_code != Some(0) && outcome.error.is_empty() {
            outcome.error = match outcome.exit_code {
                Some(code) => format!("It ended with exit code {code}."),
                None => "It ended without an exit code.".into(),
            };
        }
        if let Some(problem) = outcome.question.as_ref().and_then(|question| question.problem(&installed.manifest)) {
            log.line(&format!("question left out: {problem}"));
            outcome.question = None;
        }
        log.line(&format!("--- exit {} ---", outcome.exit_code.map_or("none".into(), |code| code.to_string())));
        log.finish()?;
        if matches!(call, Call::Run | Call::Action { .. }) {
            self.keep_last_run(id, call, started_at, &outcome)?;
        }
        Ok(outcome)
    }

    fn keep_last_run(&self, id: &str, call: &Call, started_at: i64, outcome: &Outcome) -> Result<(), CoreError> {
        self.save_last_run(
            id,
            &LastRun {
                call: call.name(),
                started_at,
                ended_at: crate::db::now_millis(),
                exit_code: outcome.exit_code,
                status: outcome.status.clone(),
                error: outcome.error.clone(),
                setting: outcome.setting.clone(),
                question: outcome.question.clone(),
            },
        )
    }

    /// The end of a connector's log, at most `bytes`.
    pub fn log(&self, id: &str, bytes: u64) -> Result<String, CoreError> {
        let path = self.get(id)?.folder.join(OURS).join("log.txt");
        let Ok(text) = std::fs::read(&path) else { return Ok(String::new()) };
        let from = text.len().saturating_sub(bytes as usize);
        let tail = String::from_utf8_lossy(&text[from..]).into_owned();
        // Start at a whole line.
        Ok(if from > 0 { tail.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or(tail) } else { tail })
    }
}

fn read_message(message: &Value, outcome: &mut Outcome) {
    let text = |key: &str| message.get(key).and_then(Value::as_str).map(str::to_string);
    if let Some(status) = text("status") {
        outcome.status = status;
    }
    if let Some(progress) = message.get("progress").and_then(Value::as_f64) {
        outcome.progress = Some(progress.clamp(0.0, 1.0));
    }
    if let Some(error) = text("error") {
        outcome.error = error;
        outcome.setting = text("setting").unwrap_or_default();
    }
    if let Some(question) = message.get("question") {
        outcome.question = serde_json::from_value(question.clone()).ok();
    }
    if message.get("ok").is_some() || message.get("options").is_some() {
        outcome.answer = Some(message.clone());
    }
}

/// A connector's log: lines appended with secrets masked, trimmed to its limit at the end.
struct Log {
    path: PathBuf,
    file: std::fs::File,
    secrets: Vec<String>,
}

impl Log {
    fn open(folder: &Path, secrets: Vec<String>) -> Result<Log, CoreError> {
        let path = folder.join(OURS).join("log.txt");
        std::fs::create_dir_all(folder.join(OURS))?;
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        // Short values would mask ordinary words; secrets are longer than that.
        let secrets = secrets.into_iter().filter(|secret| secret.len() >= 4).collect();
        Ok(Log { path, file, secrets })
    }

    fn line(&mut self, line: &str) {
        let masked = self.secrets.iter().fold(line.to_string(), |line, secret| line.replace(secret.as_str(), "••••"));
        let _ = writeln!(self.file, "{masked}");
    }

    fn finish(self) -> Result<(), CoreError> {
        drop(self.file);
        let size = std::fs::metadata(&self.path).map(|meta| meta.len()).unwrap_or(0);
        if size > LOG_LIMIT {
            let text = std::fs::read(&self.path)?;
            let keep = &text[text.len() - (LOG_LIMIT / 2) as usize..];
            let start = keep.iter().position(|byte| *byte == b'\n').map_or(0, |at| at + 1);
            std::fs::write(&self.path, &keep[start..])?;
        }
        Ok(())
    }
}

/// `2026-12-12 10:04:05 UTC` from milliseconds since 1970.
pub fn format_time(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", rest / 3600, rest / 60 % 60, rest % 60)
}

/// The `openboard` command a connector calls back: this executable when it is the command, or the
/// command beside the app when the app itself is running.
pub fn helper_path() -> PathBuf {
    helper_for(&std::env::current_exe().unwrap_or_else(|_| PathBuf::from("openboard")), cfg!(windows))
}

/// On Windows the command is in `bin` beside the app; on a Mac it's in the bundle's `Helpers`.
fn helper_for(exe: &Path, windows: bool) -> PathBuf {
    let name = if windows { "openboard.exe" } else { "openboard" };
    if exe.file_name().is_some_and(|file| file == name) {
        return exe.to_path_buf();
    }
    let beside_app = if windows {
        exe.parent().map(|folder| folder.join("bin").join(name))
    } else {
        exe.parent().and_then(Path::parent).map(|contents| contents.join("Helpers").join(name))
    };
    beside_app.filter(|path| path.is_file()).unwrap_or_else(|| exe.to_path_buf())
}

#[cfg(test)]
mod helper_tests {
    use super::*;

    #[test]
    fn a_connector_calls_the_command_beside_the_app() {
        let root = std::env::temp_dir().join(format!("openboard-helper-{}", uuid::Uuid::new_v4()));
        for (windows, app, command) in [
            (true, "OpenBoard.exe", "bin/openboard.exe"),
            (false, "Contents/MacOS/OpenBoard", "Contents/Helpers/openboard"),
        ] {
            let (app, command) = (root.join(app), root.join(command));
            assert_eq!(helper_for(&app, windows), app, "without the command, the app itself");
            std::fs::create_dir_all(command.parent().unwrap()).unwrap();
            std::fs::write(&command, "").unwrap();
            assert_eq!(helper_for(&app, windows), command);
            assert_eq!(helper_for(&command, windows), command, "the command runs itself");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::connector::tests::fixture;
    use serde_json::json;

    fn manifest() -> Value {
        json!({
            "id": "echo", "name": "Echo", "version": "1.0.0",
            "run": { "macos": "bin/run", "linux": "bin/run" },
            "mode": "manual", "permissions": ["read"], "check": true,
            "settings": [
                { "key": "token", "label": "Token", "type": "secret", "required": true },
                { "key": "repo", "label": "Repo", "type": "choice", "options_from": "repos" }
            ],
            "actions": [{ "id": "import", "label": "Import", "input": "file" }, { "id": "ping", "label": "Ping" }],
            "contract": 1
        })
    }

    const SCRIPT: &str = r#"#!/bin/sh
input=$(cat)
case "$1" in
  run)
    echo "starting with $input" >&2
    echo '{"progress": 0.5}'
    echo "plain output"
    echo "{\"status\": \"Synced as $OPENBOARD_CONNECTOR via $(basename "$OPENBOARD")\"}"
    ;;
  check) echo '{"ok": true, "message": "Signed in"}' ;;
  options) echo "{\"options\": [{\"value\": \"$2\", \"label\": \"A repo\"}]}" ;;
  action)
    if [ "$2" = "ping" ]; then echo '{"error": "Token expired", "setting": "token"}'; exit 3; fi
    echo "{\"status\": \"Imported $3\"}" ;;
  slow) sleep 5 ;;
esac
"#;

    #[test]
    fn a_run_can_ask_and_its_actions_answer() {
        let mut manifest = manifest();
        manifest["settings"] = json!([]);
        manifest["actions"] =
            json!([{ "id": "send", "label": "Send", "hidden": true }, { "id": "ping", "label": "Ping" }]);
        let script = r#"#!/bin/sh
cat > /dev/null
case "$1" in
  run)
    echo '{"status": "Waiting for you"}'
    echo '{"question": {"title": "Send 2 changes?", "message": "Made here.", "choices": [{"action": "send", "label": "Send", "destructive": true}]}}' ;;
  action)
    if [ "$2" = "ping" ]; then echo '{"question": {"title": "Bad", "choices": [{"action": "nope", "label": "Nope"}]}}'; exit 0; fi
    echo '{"status": "Sent"}' ;;
esac
"#;
        let (source, connectors) = fixture(manifest, script);
        connectors.add(&source).unwrap();
        let none = |_: &Value| {};
        let asked = connectors.call("echo", &Call::Run, &setting(), None, None, none).unwrap();
        let question = asked.question.unwrap();
        assert_eq!((question.title.as_str(), question.choices[0].destructive), ("Send 2 changes?", true));
        assert_eq!(connectors.get("echo").unwrap().last_run.unwrap().question.unwrap().message, "Made here.");

        let bad =
            connectors.call("echo", &Call::Action { id: "ping".into(), input: None }, &setting(), None, None, none);
        assert_eq!(bad.unwrap().question, None, "a choice that isn't an action leaves the question out");
        assert!(connectors.log("echo", 10_000).unwrap().contains("question left out"));

        connectors.call("echo", &Call::Run, &setting(), None, None, none).unwrap();
        let answered =
            connectors.call("echo", &Call::Action { id: "send".into(), input: None }, &setting(), None, None, none);
        assert_eq!(answered.unwrap().status, "Sent");
        assert_eq!(connectors.get("echo").unwrap().last_run.unwrap().question, None, "answered");
    }

    fn setting() -> Setting {
        Setting {
            helper: PathBuf::from("/usr/local/bin/openboard"),
            store_path: "/tmp/x.sqlite".into(),
            projects: vec![],
        }
    }

    #[test]
    fn calls_carry_settings_in_and_status_out_and_the_log_hides_secrets() {
        let (source, connectors) = fixture(manifest(), SCRIPT);
        connectors.add(&source).unwrap();
        let none = |_: &Value| {};
        assert!(
            connectors
                .call("echo", &Call::Run, &setting(), None, None, none)
                .unwrap_err()
                .to_string()
                .contains("needs Token")
        );
        connectors.set("echo", "token", Some(json!("hunter22")), None).unwrap();

        let mut seen = Vec::new();
        let outcome =
            connectors.call("echo", &Call::Run, &setting(), None, None, |line| seen.push(line.clone())).unwrap();
        assert_eq!(outcome.exit_code, Some(0));
        assert_eq!(outcome.status, "Synced as echo via openboard");
        assert_eq!((outcome.progress, seen.len()), (Some(0.5), 2));
        let log = connectors.log("echo", 10_000).unwrap();
        assert!(log.contains("plain output") && log.contains("\"token\":\"••••\""), "{log}");
        assert!(!log.contains("hunter22"), "{log}");
        assert_eq!(connectors.get("echo").unwrap().last_run.unwrap().status, "Synced as echo via openboard");

        let check = connectors.call("echo", &Call::Check, &setting(), None, None, none).unwrap();
        assert_eq!(check.answer, Some(json!({ "ok": true, "message": "Signed in" })));
        let options = connectors.call("echo", &Call::Options("repos".into()), &setting(), None, None, none).unwrap();
        assert_eq!(options.answer.unwrap()["options"][0]["value"], "repos");
        assert!(connectors.call("echo", &Call::Options("nope".into()), &setting(), None, None, none).is_err());

        let import = Call::Action { id: "import".into(), input: Some("/tmp/file.json".into()) };
        assert_eq!(
            connectors.call("echo", &import, &setting(), None, None, none).unwrap().status,
            "Imported /tmp/file.json"
        );
        assert!(
            connectors
                .call("echo", &Call::Action { id: "import".into(), input: None }, &setting(), None, None, none)
                .is_err()
        );
        let ping = connectors
            .call("echo", &Call::Action { id: "ping".into(), input: None }, &setting(), None, None, none)
            .unwrap();
        assert_eq!((ping.exit_code, ping.error.as_str(), ping.setting.as_str()), (Some(3), "Token expired", "token"));
        let last = connectors.get("echo").unwrap().last_run.unwrap();
        assert_eq!((last.call.as_str(), last.setting.as_str()), ("action ping", "token"));
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_call_that_takes_too_long_or_is_stopped_ends() {
        let mut slow = manifest();
        slow["actions"] = json!([{ "id": "wait", "label": "Wait" }]);
        let (source, connectors) = fixture(slow, "#!/bin/sh\nsleep 5\n");
        connectors.add(&source).unwrap();
        connectors.set("echo", "token", Some(json!("hunter22")), None).unwrap();
        let wait = Call::Action { id: "wait".into(), input: None };
        let started = Instant::now();
        let outcome =
            connectors.call("echo", &wait, &setting(), Some(Duration::from_millis(200)), None, |_| {}).unwrap();
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!((outcome.exit_code, outcome.error.as_str()), (None, "Took too long and was stopped."));
        let stop = AtomicBool::new(true);
        let outcome = connectors.call("echo", &wait, &setting(), None, Some(&stop), |_| {}).unwrap();
        assert_eq!(outcome.error, "Stopped.");
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn times_read_as_dates() {
        assert_eq!(format_time(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_time(1_797_107_872_585), "2026-12-12 20:37:52 UTC");
    }
}
