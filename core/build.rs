use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const GUIDE_END: &str = "<!-- The app's built-in guide";

fn main() -> ExitCode {
    match generate_guide() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("openboard-core build script failed: {message}");
            ExitCode::FAILURE
        }
    }
}

fn generate_guide() -> Result<(), String> {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR")
        .map_err(|err| format!("CARGO_MANIFEST_DIR is not set ({err}); run via cargo"))?;
    let out_dir = env::var("OUT_DIR").map_err(|err| format!("OUT_DIR is not set ({err}); run via cargo"))?;
    let agents_path = Path::new(&manifest_dir).join("../AGENTS.md");
    println!("cargo:rerun-if-changed=../AGENTS.md");

    let raw =
        fs::read_to_string(&agents_path).map_err(|err| format!("could not read {}: {err}", agents_path.display()))?;
    let guide = raw.split(GUIDE_END).next().unwrap_or(&raw).trim_end();
    let out_path = Path::new(&out_dir).join("agent_guide.txt");
    fs::write(&out_path, guide).map_err(|err| format!("could not write {}: {err}", out_path.display()))
}
