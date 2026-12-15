//! `openboard sync`.

use super::*;

/// The `openboard sync` commands, as `openboard sync` and `openboard help` list them.
pub(crate) const HELP: &str = "\
Sync with your other devices (the same as Settings › Sync in the app):

openboard sync new-key              turn sync on with a new key (while on: change the key)
openboard sync join                 turn sync on with another device's key, read from stdin
openboard sync off                  stop syncing (the data stays)
openboard sync reset                start over with the other devices (the data stays)
openboard sync devices <host>…      addresses to try besides Wi-Fi and Tailscale
openboard sync status [--show-key]  on or off, this device's id, the addresses
openboard sync serve                stay running and sync (for an always-on machine)";

/// Reads a sync key from the first line of `input`.
pub(super) fn read_key(input: &mut dyn std::io::BufRead) -> Result<SyncKey, CoreError> {
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| CoreError::invalid(e.to_string()))?;
    SyncKey::parse(line.trim())
}

/// What `openboard sync status` prints. The key only with `--show-key`, so a status check pasted
/// into a chat or a bug report doesn't give it away.
pub(super) fn status_json(engine: &Engine, show_key: bool) -> Result<serde_json::Value, CoreError> {
    let key = engine.key()?;
    let mut json = serde_json::json!({
        "on": key.is_some(),
        "device": engine.device()?,
        "other_devices": engine.other_devices()?,
    });
    if show_key {
        json["key"] = serde_json::json!(key.map(|k| k.display()));
    }
    Ok(json)
}

/// `openboard sync …`, for a Mac without the app open, a Windows PC (whose app has no Sync tab yet),
/// or an always-on Linux box.
pub(crate) fn run_command(store_path: &str, args: &[String]) -> i32 {
    let fail = |message: String| {
        eprintln!("openboard: {message}");
        1
    };
    // A connector runs with only what it was allowed, and the sync key isn't part of that.
    if std::env::var_os("OPENBOARD_CONNECTOR").is_some_and(|id| !id.is_empty()) {
        return fail("A connector can't use openboard sync.".into());
    }
    let engine = match Engine::open(store_path) {
        Ok(engine) => engine,
        Err(error) => return fail(error.to_string()),
    };
    let name = std::env::var("OPENBOARD_DEVICE_NAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "OpenBoard server".to_string());
    let result = match args.first().map(String::as_str) {
        // Also how to change the key: the other devices then join with the new one.
        Some("new-key") => SyncKey::generate().and_then(|key| {
            engine.turn_on(&key)?;
            println!("{}", key.display());
            Ok(())
        }),
        // The key comes in on stdin, so it stays out of the shell's history and the process list.
        Some("join") if args.len() > 1 => {
            Err(CoreError::invalid("Paste the key when asked, or pipe it in: openboard sync join < key.txt"))
        }
        Some("join") => {
            if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                eprint!("Sync key (from Settings › Sync on your other Mac): ");
            }
            read_key(&mut std::io::stdin().lock()).and_then(|key| {
                engine.turn_on(&key)?;
                println!("sync is on");
                Ok(())
            })
        }
        Some("off") => engine.turn_off().map(|_| println!("sync is off")),
        Some("reset") => engine.reset().map(|_| println!("this device syncs again as a new one")),
        Some("devices") => {
            let joined = args[1..].join("\n");
            engine.set_meta("other_devices", (!joined.is_empty()).then_some(joined.as_str())).map(|_| ())
        }
        Some("status") => status_json(&engine, args.iter().any(|a| a == "--show-key")).map(|json| println!("{json}")),
        Some("serve") => {
            if engine.key().ok().flatten().is_none() {
                return fail("Sync is off. Run `openboard sync join` and paste the key from Settings › Sync.".into());
            }
            drop(engine);
            match SyncService::start(store_path.to_string(), name) {
                Ok(_service) => loop {
                    std::thread::sleep(Duration::from_secs(3600));
                },
                Err(error) => Err(error),
            }
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    match result {
        Ok(()) => 0,
        Err(error) => fail(error.to_string()),
    }
}
