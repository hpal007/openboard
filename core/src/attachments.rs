use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::MAX_ATTACHMENT_BYTES;

const COPY_BUFFER_BYTES: usize = 64 * 1024;
const MAX_EXTENSION_LEN: usize = 16;

/// Folder beside the SQLite file where local attachment bytes live, or `None` for `:memory:`.
pub(crate) fn dir_for_store(store_path: &str) -> Option<PathBuf> {
    if store_path == crate::store::IN_MEMORY {
        return None;
    }
    let path = Path::new(store_path);
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    Some(parent.join("attachments"))
}

pub(crate) fn require_dir(dir: Option<&Path>) -> Result<&Path, CoreError> {
    dir.ok_or_else(|| CoreError::invalid("File attachments are not supported for in-memory stores."))
}

/// Validates a display filename: non-empty, no path separators, not `.` or `..`, no control characters.
pub(crate) fn validate_filename(value: &str) -> Result<String, CoreError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(CoreError::invalid("Attachment filename cannot be empty."));
    }
    if matches!(trimmed, "." | "..") || trimmed.contains(['/', '\\', '\0']) || trimmed.chars().any(char::is_control) {
        return Err(CoreError::invalid(format!("'{trimmed}' is not a valid attachment filename.")));
    }
    Ok(trimmed.to_string())
}

/// Uses `filename` when given, otherwise the basename of `source_path`.
pub(crate) fn resolve_display_name(source_path: &str, filename: Option<&str>) -> Result<String, CoreError> {
    match filename {
        Some(name) => validate_filename(name),
        None => {
            let base = Path::new(source_path)
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| CoreError::invalid("Could not determine the attachment filename."))?;
            validate_filename(base)
        }
    }
}

/// PR #90-compatible flat storage key: `<uuid32>.<ext>` (or `<uuid32>` without a valid extension).
pub(crate) fn make_storage_key(filename: &str, source_path: &str) -> String {
    let id = uuid::Uuid::new_v4().simple();
    let raw_ext = Path::new(filename).extension().or_else(|| Path::new(source_path).extension());
    match sanitize_extension(raw_ext.and_then(|ext| ext.to_str())) {
        Some(ext) => format!("{id}.{ext}"),
        None => id.to_string(),
    }
}

fn sanitize_extension(ext: Option<&str>) -> Option<String> {
    let lower = ext?.to_ascii_lowercase();
    let valid = (1..=MAX_EXTENSION_LEN).contains(&lower.len())
        && lower.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    valid.then_some(lower)
}

/// Accepts only flat `<uuid32>` or `<uuid32>.<ext>` keys with lowercase hex and alphanumeric extensions.
pub(crate) fn validate_storage_key(key: &str) -> Result<(), CoreError> {
    let invalid = || CoreError::invalid(format!("'{key}' is not a valid attachment storage key."));
    let (stem, ext) = match key.split_once('.') {
        Some((stem, ext)) => (stem, Some(ext)),
        None => (key, None),
    };
    let stem_ok = stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let ext_ok = match ext {
        None => true,
        Some(ext) => {
            (1..=MAX_EXTENSION_LEN).contains(&ext.len())
                && ext.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
    };
    if stem_ok && ext_ok { Ok(()) } else { Err(invalid()) }
}

/// Resolves `storage_key` strictly inside `dir`, rejecting traversal, symlinks, and non-regular files.
/// Missing files still resolve to their expected path inside `dir` so callers can report `exists: false`.
pub(crate) fn resolve_path(dir: &Path, storage_key: &str) -> Result<PathBuf, CoreError> {
    validate_storage_key(storage_key)?;
    let canon_dir = match fs::canonicalize(dir) {
        Ok(canon) => canon,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(dir.join(storage_key)),
        Err(error) => return Err(error.into()),
    };
    let candidate = canon_dir.join(storage_key);
    if candidate.parent() != Some(canon_dir.as_path()) {
        return Err(CoreError::invalid("Attachment path escapes the attachments directory."));
    }
    match fs::symlink_metadata(&candidate) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(candidate),
        Err(error) => Err(error.into()),
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(CoreError::invalid("Attachment path cannot be a symlink."));
            }
            if !meta.is_file() {
                return Err(CoreError::invalid("Attachment path is not a regular file."));
            }
            let canon_candidate = fs::canonicalize(&candidate)?;
            if canon_candidate.parent() != Some(canon_dir.as_path()) || !canon_candidate.starts_with(&canon_dir) {
                return Err(CoreError::invalid("Attachment path escapes the attachments directory."));
            }
            Ok(canon_candidate)
        }
    }
}

/// Validates that `source_path` exists, is a regular file, and does not exceed `MAX_ATTACHMENT_BYTES`
/// before opening it (avoiding blocking on FIFOs or wasting disk I/O).
pub(crate) fn validate_source(source_path: &str) -> Result<(), CoreError> {
    if source_path.trim().is_empty() {
        return Err(CoreError::invalid("Source file path cannot be empty."));
    }
    let meta = fs::metadata(source_path)?;
    check_source_metadata(&meta)
}

fn check_source_metadata(meta: &fs::Metadata) -> Result<(), CoreError> {
    if !meta.is_file() {
        return Err(CoreError::invalid("Only regular files can be attached."));
    }
    if meta.len() > MAX_ATTACHMENT_BYTES as u64 {
        return Err(CoreError::invalid(size_limit_message()));
    }
    Ok(())
}

fn size_limit_message() -> String {
    format!("Attachment exceeds the {} MB limit.", MAX_ATTACHMENT_BYTES / (1024 * 1024))
}

struct TempFileGuard(Option<PathBuf>);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Copies `source_path` atomically into `dir/<storage_key>` via a temp file in the same directory,
/// enforcing regular-file checks and the `MAX_ATTACHMENT_BYTES` cap during both metadata inspection
/// and streaming read.
pub(crate) fn copy_into_store(dir: &Path, source_path: &str, storage_key: &str) -> Result<i64, CoreError> {
    validate_storage_key(storage_key)?;
    validate_source(source_path)?;

    let mut source = File::open(source_path)?;
    // Re-check on the open descriptor to guard against a swap between metadata check and open.
    check_source_metadata(&source.metadata()?)?;

    fs::create_dir_all(dir)?;
    let canon_dir = fs::canonicalize(dir)?;
    let destination = canon_dir.join(storage_key);
    if destination.parent() != Some(canon_dir.as_path()) {
        return Err(CoreError::invalid("Attachment path escapes the attachments directory."));
    }
    match fs::symlink_metadata(&destination) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => return Err(CoreError::Storage { message: "Attachment destination already exists.".into() }),
    }

    let temp_path = canon_dir.join(format!(".tmp-{}", uuid::Uuid::new_v4().simple()));
    let mut temp = OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
    let mut guard = TempFileGuard(Some(temp_path.clone()));

    let mut buf = vec![0u8; COPY_BUFFER_BYTES];
    let mut total: u64 = 0;
    let limit = MAX_ATTACHMENT_BYTES as u64;
    loop {
        let read = source.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > limit {
            return Err(CoreError::invalid(size_limit_message()));
        }
        temp.write_all(&buf[..read])?;
    }
    temp.sync_all()?;
    drop(temp);

    fs::rename(&temp_path, &destination)?;
    guard.0 = None;
    Ok(total as i64)
}

/// Best-effort deletion of a stored attachment file after the database commit has succeeded.
pub(crate) fn remove_file_best_effort(dir: Option<&Path>, storage_key: &str) {
    let Some(dir) = dir else { return };
    if let Ok(path) = resolve_path(dir, storage_key) {
        let _ = fs::remove_file(path);
    }
}

pub(crate) fn remove_files_best_effort(dir: Option<&Path>, storage_keys: &[String]) {
    for key in storage_keys {
        remove_file_best_effort(dir, key);
    }
}

/// What backing up or restoring attachment files did. `missing` are files found nowhere.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AttachmentCopies {
    pub copied: u32,
    pub missing: u32,
}

/// The apps' `Backups` folder beside the store. Its JSON files share one `attachments/` in it.
pub(crate) fn backups_dir(attachments_dir: &Path) -> PathBuf {
    attachments_dir.with_file_name("Backups")
}

/// Copies into `to` each file it doesn't have yet, from the first of `sources` that has it. A file
/// that can't be copied doesn't stop the others; the first error comes back once they're done.
pub(crate) fn copy_missing(
    storage_keys: &[String],
    sources: &[PathBuf],
    to: &Path,
) -> Result<AttachmentCopies, CoreError> {
    let mut copies = AttachmentCopies::default();
    let mut failure = None;
    for key in storage_keys {
        if stored_file(to, key).is_some() {
            continue;
        }
        let Some(source) = sources.iter().find_map(|dir| stored_file(dir, key)) else {
            copies.missing += 1;
            continue;
        };
        match clone_file(&source, to, key) {
            Ok(()) => copies.copied += 1,
            Err(error) => failure = failure.or(Some(error)),
        }
    }
    failure.map_or(Ok(copies), Err)
}

fn stored_file(dir: &Path, storage_key: &str) -> Option<PathBuf> {
    resolve_path(dir, storage_key).ok().filter(|path| path.is_file())
}

/// `fs::copy` lets the file system share the bytes where it can (APFS, Btrfs, ReFS), so a copy
/// takes no space until the original is deleted.
fn clone_file(source: &Path, dir: &Path, storage_key: &str) -> Result<(), CoreError> {
    check_source_metadata(&fs::metadata(source)?)?;
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".tmp-{}", uuid::Uuid::new_v4().simple()));
    let mut guard = TempFileGuard(Some(temp.clone()));
    fs::copy(source, &temp)?;
    // A copy cut short by a power loss would pass for a whole one from then on. A read-only file
    // can't be opened for this, and copies fine without it.
    if let Ok(file) = OpenOptions::new().append(true).open(&temp) {
        file.sync_all()?;
    }
    fs::rename(&temp, dir.join(storage_key))?;
    guard.0 = None;
    Ok(())
}

/// Deletes the copies in `<backups>/attachments/` that neither the store (`in_store`) nor a JSON
/// file in `backups` mentions. When one of those can't be read, everything stays.
pub(crate) fn prune_backup(backups: &Path, in_store: &HashSet<String>) -> Result<(), CoreError> {
    let copies = backups.join("attachments");
    let mut unused: HashSet<String> = file_names(&copies)?;
    unused.retain(|name| validate_storage_key(name).is_ok() && !in_store.contains(name));
    if unused.is_empty() {
        return Ok(());
    }
    for name in file_names(backups)?.iter().filter(|name| name.ends_with(".json")) {
        let listed = fs::read(backups.join(name)).ok().and_then(|json| serde_json::from_slice::<Listed>(&json).ok());
        let Some(listed) = listed else { return Ok(()) };
        for attachment in listed.attachments {
            unused.remove(&attachment.storage_key);
        }
    }
    remove_files_best_effort(Some(&copies), &unused.into_iter().collect::<Vec<_>>());
    Ok(())
}

/// The part of an export file that names its attachments' files.
#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    attachments: Vec<ListedAttachment>,
}

#[derive(Deserialize)]
struct ListedAttachment {
    storage_key: String,
}

/// The names in `dir`; none when there is no such folder.
fn file_names(dir: &Path) -> Result<HashSet<String>, CoreError> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(HashSet::new()),
        Err(error) => Err(error.into()),
    }
}

/// Best-effort MIME type derived from the filename extension, falling back to `storage_key`.
pub(crate) fn mime_type_for(filename: &str, storage_key: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .or_else(|| Path::new(storage_key).extension())
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("heic") => "image/heic",
        Some("heif") => "image/heif",
        Some("tif" | "tiff") => "image/tiff",
        Some("avif") => "image/avif",
        Some("pdf") => "application/pdf",
        Some("txt" | "log") => "text/plain",
        Some("md" | "markdown") => "text/markdown",
        Some("csv") => "text/csv",
        Some("tsv") => "text/tab-separated-values",
        Some("html" | "htm") => "text/html",
        Some("css") => "text/css",
        Some("xml") => "application/xml",
        Some("json") => "application/json",
        Some("yaml" | "yml") => "application/yaml",
        Some("toml") => "application/toml",
        Some("rtf") => "application/rtf",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("ppt") => "application/vnd.ms-powerpoint",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        Some("odt") => "application/vnd.oasis.opendocument.text",
        Some("ods") => "application/vnd.oasis.opendocument.spreadsheet",
        Some("odp") => "application/vnd.oasis.opendocument.presentation",
        Some("zip") => "application/zip",
        Some("gz") => "application/gzip",
        Some("tar") => "application/x-tar",
        Some("7z") => "application/x-7z-compressed",
        Some("rar") => "application/vnd.rar",
        Some("bz2") => "application/x-bzip2",
        Some("xz") => "application/x-xz",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("ogg") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_attachments_dir_beside_store_and_rejects_memory() {
        assert_eq!(dir_for_store(crate::store::IN_MEMORY), None);
        assert_eq!(dir_for_store("/tmp/foo/OpenBoard.sqlite"), Some(PathBuf::from("/tmp/foo/attachments")));
        assert_eq!(dir_for_store("OpenBoard.sqlite"), Some(PathBuf::from("./attachments")));
    }

    #[test]
    fn validates_storage_keys_strictly() {
        let id = "0123456789abcdef0123456789abcdef";
        for valid in [id, &format!("{id}.png"), &format!("{id}.tar"), &format!("{id}.webmanifest")] {
            assert!(validate_storage_key(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "../secret.png",
            &format!("../{id}.png"),
            &format!("sub/{id}.png"),
            &format!("{id}.PNG"),
            &format!("{id}.tar.gz"),
            &format!("{id}."),
            "0123456789ABCDEF0123456789abcdef.png",
            "0123456789abcdef.png",
            &format!(".tmp-{id}"),
            &format!("{id}.a/b"),
        ] {
            assert!(validate_storage_key(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn generates_pr90_compatible_keys_and_mime_types() {
        let key = make_storage_key("SCAN.PDF", "/tmp/blob");
        assert!(validate_storage_key(&key).is_ok(), "{key}");
        assert!(key.ends_with(".pdf"), "{key}");
        assert_eq!(mime_type_for("SCAN.PDF", &key), "application/pdf");

        let fallback = make_storage_key("Screenshot", "/tmp/shot.PNG");
        assert!(fallback.ends_with(".png"), "{fallback}");
        assert_eq!(mime_type_for("Screenshot", &fallback), "image/png");

        let plain = make_storage_key("notes.a b", "/tmp/blob.bin");
        assert!(!plain.contains('.'), "{plain}");
        assert_eq!(mime_type_for("notes.a b", &plain), "application/octet-stream");
    }

    #[test]
    fn validates_filenames() {
        assert_eq!(validate_filename("  brief.pdf  ").unwrap(), "brief.pdf");
        for bad in ["", "   ", ".", "..", "a/b.pdf", "a\\b.pdf", "a\0b.pdf", "a\nb.pdf"] {
            assert!(validate_filename(bad).is_err(), "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_inside_attachments_dir() {
        let root = std::env::temp_dir().join(format!("openboard-attach-symlink-{}", uuid::Uuid::new_v4()));
        let dir = root.join("attachments");
        fs::create_dir_all(&dir).unwrap();
        let outside = root.join("outside.txt");
        fs::write(&outside, "secret").unwrap();
        let key = format!("{}.txt", uuid::Uuid::new_v4().simple());
        std::os::unix::fs::symlink(&outside, dir.join(&key)).unwrap();

        assert!(resolve_path(&dir, &key).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_directories_and_oversized_files() {
        let root = std::env::temp_dir().join(format!("openboard-attach-src-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let dir = root.join("attachments");
        let key = format!("{}.bin", uuid::Uuid::new_v4().simple());
        assert!(copy_into_store(&dir, root.to_str().unwrap(), &key).is_err());

        let big = root.join("big.bin");
        let file = File::create(&big).unwrap();
        file.set_len(MAX_ATTACHMENT_BYTES as u64 + 1).unwrap();
        assert!(copy_into_store(&dir, big.to_str().unwrap(), &key).is_err());
        assert!(!dir.exists());

        fs::remove_dir_all(&root).unwrap();
    }
}
