use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 4310;
pub const DEFAULT_HOST: &str = "127.0.0.1";

pub fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn resolve_data_dir(root: &Path, env_override: Option<&str>) -> PathBuf {
    if let Some(ov) = env_override
        && !ov.trim().is_empty()
    {
        return PathBuf::from(ov);
    }
    let is_node_modules = root
        .components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case("node_modules"));
    if is_node_modules {
        home_dir().join(".my-office")
    } else {
        root.join("data")
    }
}

fn is_dir_writable(dir: &Path) -> bool {
    static PROBE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let seq = PROBE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe = dir.join(format!(".write-probe-{}-{seq}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn fallback_user_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData\\Local"))
            .join("AgentsStation")
            .join("data")
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local/share"))
            .join("agents-station")
    }
}

pub fn resolve_data_dir_writable(root: &Path, env_override: Option<&str>) -> PathBuf {
    if let Some(ov) = env_override
        && !ov.trim().is_empty()
    {
        return PathBuf::from(ov);
    }
    let preferred = resolve_data_dir(root, None);
    if is_dir_writable(&preferred) {
        preferred
    } else {
        fallback_user_data_dir()
    }
}

pub fn resolve_claude_dir(env_override: Option<&str>) -> PathBuf {
    if let Some(ov) = env_override
        && !ov.trim().is_empty()
    {
        return PathBuf::from(ov);
    }
    home_dir().join(".claude")
}

/// Resolves default runtime `data/` dir using `OFFICE_DATA_DIR` or anchoring to the executable's install root,
/// falling back to a per-user writable data directory when the install root is read-only.
pub fn default_data_dir() -> PathBuf {
    let env_dir = std::env::var("OFFICE_DATA_DIR").ok();
    let root = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    resolve_data_dir_writable(&root, env_dir.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_data_dir_honors_override_and_node_modules() {
        let root = Path::new("D:/mystation/agents-station");
        assert_eq!(
            resolve_data_dir(root, Some("D:/tmp/custom-data")),
            PathBuf::from("D:/tmp/custom-data")
        );
        assert_eq!(resolve_data_dir(root, None), root.join("data"));

        let nm = Path::new("C:/Users/me/AppData/Roaming/npm/node_modules/my-office");
        assert_eq!(resolve_data_dir(nm, None), home_dir().join(".my-office"));
    }

    #[test]
    fn resolve_data_dir_writable_falls_back_when_root_unwritable_and_honors_override() {
        let tmp = tempfile::tempdir().unwrap();
        let writable_root = tmp.path().join("portable");
        std::fs::create_dir_all(&writable_root).unwrap();
        assert_eq!(
            resolve_data_dir_writable(&writable_root, None),
            writable_root.join("data")
        );

        let blocking_file = tmp.path().join("read-only-root-file");
        std::fs::write(&blocking_file, b"not a dir").unwrap();
        assert_eq!(
            resolve_data_dir_writable(&blocking_file, None),
            fallback_user_data_dir()
        );

        let override_dir = tmp.path().join("explicit-override");
        assert_eq!(
            resolve_data_dir_writable(&blocking_file, override_dir.to_str()),
            override_dir
        );
    }
}
