use crate::CoreError;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GitCommit {
    pub id: String,
    /// Git committer timestamp in strict ISO 8601, including its original UTC offset.
    pub timestamp: String,
}

fn run(path: &str, args: &[&str]) -> Result<String, CoreError> {
    let mut command = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: background Git lookups must not flash a console window in the GUI app.
        command.creation_flags(0x08000000);
    }
    // Resolve only in the configured repository, never one injected by the launching shell.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .args(["--no-pager", "--no-replace-objects", "-c", "log.showSignature=false", "-C", path])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|_| CoreError::invalid("Git could not be started. Install Git and try again."))?;
    if !output.status.success() {
        return Err(CoreError::invalid(
            "Git could not resolve this repository or commit. Check the local repository path and use an unambiguous commit ID.",
        ));
    }
    String::from_utf8(output.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|_| CoreError::invalid("Git returned invalid text."))
}

pub(crate) fn repository(path: &str) -> Result<String, CoreError> {
    if !std::path::Path::new(path).is_absolute() {
        return Err(CoreError::invalid("Choose an absolute local Git repository path."));
    }
    run(path, &["rev-parse", "--show-toplevel"])
}

pub(crate) fn resolve(path: &str, id: &str) -> Result<GitCommit, CoreError> {
    if !(4..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::invalid("Enter at least four hexadecimal characters of a Git commit ID."));
    }
    let full = run(path, &["rev-parse", "--verify", "--end-of-options", &format!("{id}^{{commit}}")])?;
    // No diff, external diff driver, hook, shell, or network operation is involved.
    let mut timestamp = run(path, &["show", "--no-patch", "--no-notes", "--format=%cI", &full, "--"])?;
    // Recent Git writes UTC in strict ISO 8601 as `Z`; normalize to `+00:00` for our stored format.
    if timestamp.ends_with('Z') {
        timestamp.pop();
        timestamp.push_str("+00:00");
    }
    crate::model::validate_commit_metadata(Some(&full), Some(&timestamp))?;
    Ok(GitCommit { id: full, timestamp })
}

#[cfg(test)]
fn commit_at(path: &str, message: &str, committer_date: &str) -> String {
    let result = Command::new("git")
        .args([
            "-C",
            path,
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            message,
        ])
        .env("GIT_AUTHOR_DATE", "2026-12-05T01:02:03+00:00")
        .env("GIT_COMMITTER_DATE", committer_date)
        .output()
        .unwrap();
    assert!(result.status.success());
    run(path, &["rev-parse", "HEAD"]).unwrap()
}

#[cfg(test)]
pub(crate) fn test_repository() -> (String, String) {
    let path = std::env::temp_dir().join(format!("openboard-git-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&path).unwrap();
    let path = path.to_str().unwrap().to_owned();
    run(&path, &["init", "--quiet"]).unwrap();
    let id = commit_at(&path, "Fixture", "2026-12-06T12:34:56+05:30");
    (path, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_details_and_github_links_use_the_resolved_commit() {
        let (path, id) = test_repository();
        run(&path, &["remote", "add", "origin", "git@github.com:example/project.git"]).unwrap();
        let shown = details(&path, &id[..7]).unwrap();
        assert_eq!(shown.id, id);
        assert!(shown.text.contains("Fixture"));
        assert!(shown.text.contains(&format!("commit {}", &id[..7])));
        assert_eq!(shown.github_url, Some(format!("https://github.com/example/project/commit/{id}")));
        assert!(github_commit_url("https://example.com/private/repo", &id).is_none());
        assert!(github_commit_url("https://github.com/a/../repo", &id).is_none());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn resolves_only_commit_objects_and_preserves_committer_offset() {
        let (path, id) = test_repository();
        let commit = resolve(&path, &id[..7]).unwrap();
        assert_eq!(commit.id, id);
        assert_eq!(commit.timestamp, "2026-12-06T12:34:56+05:30");
        for invalid in ["HEAD", "--help", "deadbeef", "a", "$(touch /tmp/not-executed)"] {
            assert!(resolve(&path, invalid).is_err());
        }
        let tree = run(&path, &["rev-parse", "HEAD^{tree}"]).unwrap();
        assert!(resolve(&path, &tree).is_err());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn normalizes_utc_committer_timestamps() {
        let (path, _) = test_repository();
        for (i, date) in
            ["2026-12-06T12:34:56+00:00", "2026-12-06T12:34:56-00:00", "2026-12-06T12:34:56Z"].into_iter().enumerate()
        {
            let id = commit_at(&path, &format!("UTC {i}"), date);
            let commit = resolve(&path, &id[..7]).unwrap();
            assert_eq!(commit.id, id);
            assert_eq!(commit.timestamp, "2026-12-06T12:34:56+00:00");
            assert_eq!(details(&path, &id[..7]).unwrap().id, id);
        }
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CommitDetails {
    pub id: String,
    pub repository: String,
    pub text: String,
    pub github_url: Option<String>,
}

pub(crate) fn details(path: &str, id: &str) -> Result<CommitDetails, CoreError> {
    let commit = resolve(path, id)?;
    let text = run(
        path,
        &[
            "show",
            "--no-ext-diff",
            "--no-textconv",
            "--no-notes",
            "--format=fuller",
            "--abbrev-commit",
            "--abbrev=7",
            "--date=iso-strict",
            "--stat",
            &commit.id,
            "--",
        ],
    )?;
    let github_url =
        run(path, &["remote", "get-url", "origin"]).ok().and_then(|remote| github_commit_url(&remote, &commit.id));
    Ok(CommitDetails { id: commit.id, repository: path.into(), text, github_url })
}

fn github_commit_url(remote: &str, id: &str) -> Option<String> {
    let path = ["git@github.com:", "https://github.com/", "ssh://git@github.com/", "http://github.com/"]
        .iter()
        .find_map(|prefix| remote.strip_prefix(prefix))?
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let pieces: Vec<_> = path.split('/').collect();
    if pieces.len() != 2
        || pieces.iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || !part.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
    {
        return None;
    }
    Some(format!("https://github.com/{path}/commit/{id}"))
}
