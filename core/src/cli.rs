//! The `openboard` command: read and change OpenBoard work items from a shell or an agent.
//! The app ships it as a link to its own executable, which calls [`run`] when started under that
//! name; `src/bin/openboard.rs` is the same command for `cargo run` and tests.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::Value;

use crate::ProjectStore;
use crate::agent::{self, Command};

/// Runs one command line (the arguments after the program name) and returns its exit status.
pub fn run(mut args: Vec<String>) -> i32 {
    let store_path = take_store_option(&mut args)
        .or_else(|| std::env::var("OPENBOARD_STORE").ok().filter(|path| !path.is_empty()))
        .unwrap_or_else(default_store);

    if args.first().map(String::as_str) == Some("sync") {
        return crate::sync::run_command(&store_path, &args[1..]);
    }

    let command = match agent::parse_command(&args) {
        Ok(command) => command,
        Err(error) => return fail(&error.to_string()),
    };
    match command {
        Command::Help => {
            // The guide is what agents get over MCP too; sync is for people, so it's only here.
            println!("{}\n\n{}", agent::guide(), crate::sync::HELP);
            return 0;
        }
        Command::Refused(message) => return fail(&message),
        _ => {}
    }
    // The app creates the store; an agent pointed at a missing file is most likely a typo.
    if !std::path::Path::new(&store_path).exists() {
        return fail(&format!("No OpenBoard data at {store_path}. Open the app once, or pass --store <path>."));
    }
    let store = match ProjectStore::open(store_path.clone()) {
        Ok(store) => store,
        Err(error) => return fail(&error.to_string()),
    };
    // A connector the runner started may do only what it asked for when it was added.
    let connector = match running_connector(&store_path) {
        Ok(connector) => connector,
        Err(error) => return fail(&error.to_string()),
    };
    if let Some(manifest) = &connector
        && let Err(error) = check_command(manifest, &command)
    {
        return fail(&error.to_string());
    }
    match command {
        Command::Mcp => {
            store.set_actor("mcp");
            serve_mcp(&store)
        }
        Command::Tool(tool, arguments) => {
            store.set_actor(cli_actor());
            match agent::call(&store, tool, &arguments) {
                Ok(value) => {
                    println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default());
                    0
                }
                Err(error) => fail(&error.to_string()),
            }
        }
        Command::Changes { since, follow, skip_device, connector } => {
            // A connector starts where it saved its place, unless --since says otherwise.
            let since = match since {
                Some(since) => since,
                None if connector.is_empty() => 0,
                None => match store.connector_state(connector.clone()) {
                    Ok(state) => state.get("position").and_then(|value| value.parse().ok()).unwrap_or(0),
                    Err(error) => return fail(&error.to_string()),
                },
            };
            print_changes(&store, since, follow, &skip_device, &connector)
        }
        Command::Apply => {
            store.set_actor(cli_actor());
            apply_stdin(&store)
        }
        Command::Batch => {
            store.set_actor(cli_actor());
            batch_stdin(&store, connector.as_ref())
        }
        Command::Connector(words) => match crate::connector::command::run(&store, &store_path, &words) {
            Ok(Value::String(text)) => {
                print!("{text}");
                0
            }
            Ok(value) => {
                println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default());
                0
            }
            Err(error) => fail(&error.to_string()),
        },
        Command::Help | Command::Refused(_) => 0,
    }
}

/// `openboard changes`: the change feed as JSON lines, in batches. With `follow` it waits for other
/// connections' writes (the same `PRAGMA data_version` check the app makes once a second) and goes
/// on until its output is closed.
/// `openboard apply`: change lines on stdin, applied in one transaction; prints what became of them
/// and this store's device id. A line that isn't JSON is refused like any bad change.
fn apply_stdin(store: &std::sync::Arc<ProjectStore>) -> i32 {
    let mut lines = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return fail("Couldn't read the changes from stdin.") };
        if line.trim().is_empty() {
            continue;
        }
        lines.push(serde_json::from_str::<Value>(&line).unwrap_or(Value::String(line)));
    }
    let summary = match store.apply_changes(&lines) {
        Ok(summary) => summary,
        Err(error) => return fail(&error.to_string()),
    };
    let mut answer = serde_json::to_value(&summary).unwrap_or_default();
    answer["device"] = serde_json::json!(store.device().unwrap_or_default());
    println!("{}", serde_json::to_string_pretty(&answer).unwrap_or_default());
    0
}

/// `openboard batch`: tool calls on stdin, one JSON object per line, run in one transaction; prints
/// every call's answer in order, or the first failure with nothing saved.
/// The connector this command runs for (`OPENBOARD_CONNECTOR`, set by the runner), if any.
fn running_connector(store_path: &str) -> Result<Option<crate::connector::Manifest>, crate::CoreError> {
    let Some(id) = std::env::var("OPENBOARD_CONNECTOR").ok().filter(|id| !id.is_empty()) else { return Ok(None) };
    let installed = crate::connector::Connectors::for_store(store_path).get(&id).map_err(|_| {
        crate::CoreError::InvalidInput { message: format!("OPENBOARD_CONNECTOR names '{id}', which isn't installed.") }
    })?;
    Ok(Some(installed.manifest))
}

fn check_command(manifest: &crate::connector::Manifest, command: &Command) -> Result<(), crate::CoreError> {
    use crate::connector::guard;
    match command {
        Command::Tool(tool, args) => guard::check_tool(manifest, tool, args),
        Command::Changes { connector, .. } => guard::check_changes(manifest, connector),
        Command::Apply => guard::check_apply(manifest),
        Command::Mcp => Err(guard::refuse(manifest, "serve MCP")),
        Command::Connector(_) => Err(guard::refuse(manifest, "add, change, or run connectors")),
        Command::Batch | Command::Help | Command::Refused(_) => Ok(()),
    }
}

fn batch_stdin(store: &std::sync::Arc<ProjectStore>, connector: Option<&crate::connector::Manifest>) -> i32 {
    let mut calls = Vec::new();
    for (index, line) in std::io::stdin().lock().lines().enumerate() {
        let Ok(line) = line else { return fail("Couldn't read the calls from stdin.") };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(&line) {
            Ok(call) => calls.push(call),
            Err(error) => return fail(&format!("Line {} isn't JSON ({error}). Nothing was saved.", index + 1)),
        }
    }
    let check = |tool: &str, args: &Value| match connector {
        Some(manifest) => crate::connector::guard::check_tool(manifest, tool, args),
        None => Ok(()),
    };
    match agent::run_batch_checked(store, &calls, &check) {
        Ok(answers) => {
            let answer = serde_json::json!({ "calls": answers.len(), "answers": answers });
            println!("{}", serde_json::to_string_pretty(&answer).unwrap_or_default());
            0
        }
        Err(error) => fail(&error.to_string()),
    }
}

fn print_changes(
    store: &std::sync::Arc<ProjectStore>,
    mut since: i64,
    follow: bool,
    skip_device: &str,
    connector: &str,
) -> i32 {
    const BATCH: u32 = 500;
    let mut stdout = std::io::stdout();
    let mut version = store.data_version().unwrap_or_default();
    loop {
        let lines = match store.changes_for(since, BATCH, skip_device, connector) {
            Ok(lines) => lines,
            Err(error) => return fail(&error.to_string()),
        };
        for line in &lines {
            since = line["seq"].as_i64().unwrap_or(since);
            if writeln!(stdout, "{line}").is_err() {
                return 0;
            }
        }
        if stdout.flush().is_err() {
            return 0;
        }
        if lines.len() as u32 == BATCH {
            continue;
        }
        if !follow {
            return 0;
        }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let now = store.data_version().unwrap_or_default();
            if now != version {
                version = now;
                break;
            }
        }
    }
}

pub(crate) fn cli_actor() -> String {
    cli_actor_from(std::env::var("OPENBOARD_ACTOR").ok())
}

pub(crate) fn cli_actor_from(value: Option<String>) -> String {
    value.map(|value| value.trim().to_string()).filter(|value| !value.is_empty()).unwrap_or_else(|| "cli".into())
}

/// MCP over stdio: one JSON-RPC message per line in, one per line out.
fn serve_mcp(store: &std::sync::Arc<ProjectStore>) -> i32 {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(message) => agent::handle_mcp(store, &message),
            Err(error) => Some(serde_json::json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": format!("Parse error: {error}") }
            })),
        };
        if let Some(answer) = answer
            && writeln!(stdout, "{answer}").and_then(|_| stdout.flush()).is_err()
        {
            break;
        }
    }
    0
}

fn take_store_option(args: &mut Vec<String>) -> Option<String> {
    let index = args.iter().position(|arg| arg == "--store")?;
    args.remove(index);
    (index < args.len()).then(|| args.remove(index))
}

/// The store the app and the command share when no other path is given.
pub fn default_store() -> String {
    default_store_path().to_string_lossy().into_owned()
}

/// Where the app keeps its data on this platform, and so where the command looks by default:
/// `~/Library/Application Support/OpenBoard` on macOS, `%APPDATA%\OpenBoard` on Windows, and the XDG
/// data folder elsewhere.
pub fn default_store_path() -> PathBuf {
    data_folder().join("OpenBoard").join("OpenBoard.sqlite")
}

fn data_folder() -> PathBuf {
    let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        variable("HOME").unwrap_or_default().join("Library/Application Support")
    } else if cfg!(windows) {
        variable("APPDATA")
            .or_else(|| variable("USERPROFILE").map(|home| home.join("AppData").join("Roaming")))
            .unwrap_or_default()
    } else {
        variable("XDG_DATA_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| variable("HOME").map(|home| home.join(".local").join("share")))
            .unwrap_or_default()
    }
}

fn fail(message: &str) -> i32 {
    eprintln!("openboard: {message}");
    1
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_default_store_is_in_the_platform_data_folder() {
        let path = super::default_store_path();
        assert!(path.ends_with("OpenBoard/OpenBoard.sqlite"), "{}", path.display());
        if cfg!(windows) {
            assert!(path.to_string_lossy().contains("AppData") || std::env::var_os("APPDATA").is_some());
        }
    }
}
