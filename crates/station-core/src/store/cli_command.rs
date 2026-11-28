use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCli {
    pub file: PathBuf,
    pub args: Vec<String>,
    pub protocol: Option<String>,
}

pub fn resolve_cli_command(file: &Path, depth: u8) -> Option<ResolvedCli> {
    if depth > 4 || !file.is_file() {
        return None;
    }
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "cmd" | "bat") {
        static QUOTED: OnceLock<Regex> = OnceLock::new();
        let re = QUOTED.get_or_init(|| Regex::new(r#""([^"\r\n]+)""#).unwrap());
        let text = std::fs::read_to_string(file).ok()?;
        let dir = file.parent()?.to_string_lossy();
        for caps in re.captures_iter(&text) {
            let target = caps[1]
                .replace("%dp0%", &format!("{dir}\\"))
                .replace("%~dp0", &format!("{dir}\\"))
                .replace("%DP0%", &format!("{dir}\\"))
                .replace("%~DP0", &format!("{dir}\\"));
            if target.contains('%') {
                continue;
            }
            let p = Path::new(&target);
            if !p.is_absolute() {
                continue;
            }
            let lower = target.to_ascii_lowercase();
            if lower.ends_with("\\node.exe") || lower.ends_with("/node") || lower.ends_with("\\node") {
                continue;
            }
            if let Some(found) = resolve_cli_command(p, depth + 1) {
                return Some(found);
            }
        }
        return None;
    }
    Some(ResolvedCli {
        file: file.to_path_buf(),
        args: Vec::new(),
        protocol: None,
    })
}

pub fn find_in_path(names: &[&str]) -> Option<ResolvedCli> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file()
                && let Some(r) = resolve_cli_command(&candidate, 0)
            {
                return Some(r);
            }
        }
    }
    None
}

/// Discovers `claude` binary including Windows npm global package bins
/// (`<dir>/node_modules/@anthropic-ai/claude-code/bin/claude.exe` and `%APPDATA%/npm/...`).
pub fn find_claude_bin_in(search_dirs: &[PathBuf], appdata: Option<&Path>) -> Option<ResolvedCli> {
    let npm_rel = Path::new("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin")
        .join("claude.exe");
    for dir in search_dirs {
        for name in ["claude.exe", "claude.cmd", "claude"] {
            let direct = dir.join(name);
            if direct.is_file()
                && let Some(r) = resolve_cli_command(&direct, 0)
            {
                return Some(r);
            }
        }
        let npm_bin = dir.join(&npm_rel);
        if npm_bin.is_file() {
            return Some(ResolvedCli {
                file: npm_bin,
                args: Vec::new(),
                protocol: None,
            });
        }
    }
    if let Some(ad) = appdata {
        let npm_dir = ad.join("npm");
        let npm_bin = npm_dir.join(&npm_rel);
        if npm_bin.is_file() {
            return Some(ResolvedCli {
                file: npm_bin,
                args: Vec::new(),
                protocol: None,
            });
        }
        for name in ["claude.exe", "claude.cmd"] {
            let direct = npm_dir.join(name);
            if direct.is_file()
                && let Some(r) = resolve_cli_command(&direct, 0)
            {
                return Some(r);
            }
        }
    }
    None
}

pub fn find_claude_bin() -> Option<ResolvedCli> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let local_bin = crate::config::home_dir().join(".local").join("bin");
    if !dirs.contains(&local_bin) {
        dirs.push(local_bin);
    }
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    find_claude_bin_in(&dirs, appdata.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_windows_npm_claude_exe() {
        let dir = tempfile::tempdir().unwrap();
        let npm_dir = dir.path().join("npm");
        let claude_bin = npm_dir
            .join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code")
            .join("bin")
            .join("claude.exe");
        std::fs::create_dir_all(claude_bin.parent().unwrap()).unwrap();
        std::fs::write(&claude_bin, b"stub").unwrap();
        let found = find_claude_bin_in(&[npm_dir], None).expect("must find npm claude.exe");
        assert_eq!(found.file, claude_bin);
    }
}
