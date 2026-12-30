//! Thin Windows CLI launcher that delegates to `ob_cli_run` exported by `openboard_core.dll`
//! beside or above the executable, avoiding a second bundled copy of SQLite and `openboard-core`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Candidate paths for `openboard_core.dll`, checking both the invoked path and (when different,
/// e.g. via a symlink or junction) its canonical target: first in the executable's directory,
/// then in its parent directory (for `bin/openboard.exe` -> `openboard_core.dll`).
fn candidate_dll_paths(exe: &Path, canonical: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(4);
    let mut push_for = |path: &Path| {
        let Some(dir) = path.parent() else { return };
        let sibling = dir.join("openboard_core.dll");
        if !paths.contains(&sibling) {
            paths.push(sibling);
        }
        if let Some(parent) = dir.parent() {
            let above = parent.join("openboard_core.dll");
            if !paths.contains(&above) {
                paths.push(above);
            }
        }
    };
    push_for(exe);
    if let Some(canon) = canonical {
        push_for(canon);
    }
    paths
}

#[cfg(windows)]
mod launcher {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use super::candidate_dll_paths;

    type CliRunFn = unsafe extern "C" fn() -> i32;

    const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0000_0100;
    const LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: u32 = 0x0000_1000;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(
            lpLibFileName: *const u16,
            hFile: *mut core::ffi::c_void,
            dwFlags: u32,
        ) -> *mut core::ffi::c_void;
        fn GetProcAddress(hModule: *mut core::ffi::c_void, lpProcName: *const u8) -> *const core::ffi::c_void;
        fn GetLastError() -> u32;
    }

    pub(super) fn load_dll(path: &Path) -> (*mut core::ffi::c_void, u32) {
        let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` is NUL-terminated UTF-16 and `hFile` is reserved (must be null).
        // `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` resolves
        // dependencies from the DLL's own directory and system dirs, never from CWD.
        let module = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                core::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        };
        let err = if module.is_null() { unsafe { GetLastError() } } else { 0 };
        (module, err)
    }

    pub fn run() -> i32 {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(err) => {
                eprintln!("openboard: failed to locate executable: {err}");
                return 1;
            }
        };
        let canonical = std::fs::canonicalize(&exe).ok();
        let candidates = candidate_dll_paths(&exe, canonical.as_deref());

        let mut module = core::ptr::null_mut();
        let mut last_error: Option<(std::path::PathBuf, u32)> = None;
        for candidate in &candidates {
            if candidate.is_file() {
                let (loaded, err) = load_dll(candidate);
                if !loaded.is_null() {
                    module = loaded;
                    break;
                }
                last_error = Some((candidate.clone(), err));
            }
        }
        if module.is_null() {
            if let Some((path, err)) = last_error {
                eprintln!("openboard: failed to load {} (Win32 error {err})", path.display());
            } else {
                eprintln!("openboard: could not find openboard_core.dll beside or above {}", exe.display());
            }
            return 1;
        }
        // SAFETY: `module` is a valid HMODULE and symbol name is NUL-terminated ASCII.
        // We intentionally do not call `FreeLibrary` before process exit so CRT-static
        // thread-local destructors tear down cleanly with the process.
        let sym = unsafe { GetProcAddress(module, c"ob_cli_run".as_ptr().cast()) };
        if sym.is_null() {
            eprintln!("openboard: openboard_core.dll does not export ob_cli_run");
            return 1;
        }
        // SAFETY: `ob_cli_run` has signature `extern "C" fn() -> i32`.
        let func: CliRunFn = unsafe { core::mem::transmute(sym) };
        unsafe { func() }
    }
}

fn exit_byte(status: i32) -> u8 {
    u8::try_from(status).unwrap_or(1)
}

fn main() -> ExitCode {
    #[cfg(windows)]
    {
        ExitCode::from(exit_byte(launcher::run()))
    }
    #[cfg(not(windows))]
    {
        let _ = candidate_dll_paths;
        eprintln!("openboard-thin is only used on Windows.");
        ExitCode::from(exit_byte(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_sibling_then_parent_dll() {
        let exe = Path::new("/app/bin/openboard.exe");
        let paths = candidate_dll_paths(exe, None);
        assert_eq!(paths, vec![PathBuf::from("/app/bin/openboard_core.dll"), PathBuf::from("/app/openboard_core.dll")]);
    }

    #[test]
    fn includes_canonical_target_and_deduplicates() {
        let link = Path::new("/users/me/.local/bin/openboard.exe");
        let target = Path::new("/opt/OpenBoard/bin/openboard.exe");
        let paths = candidate_dll_paths(link, Some(target));
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/users/me/.local/bin/openboard_core.dll"),
                PathBuf::from("/users/me/.local/openboard_core.dll"),
                PathBuf::from("/opt/OpenBoard/bin/openboard_core.dll"),
                PathBuf::from("/opt/OpenBoard/openboard_core.dll"),
            ]
        );

        let same = candidate_dll_paths(target, Some(target));
        assert_eq!(
            same,
            vec![
                PathBuf::from("/opt/OpenBoard/bin/openboard_core.dll"),
                PathBuf::from("/opt/OpenBoard/openboard_core.dll")
            ]
        );
    }

    #[test]
    fn maps_exit_status_like_openboard_cli() {
        assert_eq!(exit_byte(0), 0);
        assert_eq!(exit_byte(1), 1);
        assert_eq!(exit_byte(-1), 1);
        assert_eq!(exit_byte(256), 1);
    }

    #[cfg(windows)]
    #[test]
    fn load_dll_reports_win32_error_when_missing() {
        let missing = std::env::temp_dir().join("openboard-missing-does-not-exist.dll");
        let (module, err) = launcher::load_dll(&missing);
        assert!(module.is_null());
        assert_ne!(err, 0);
    }
}
