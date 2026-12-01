use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCli {
    pub file: PathBuf,
    pub args: Vec<String>,
    pub protocol: Option<String>,
}

fn is_windows_pe_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(windows)]
    {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "exe" | "com") {
            return true;
        }
        let mut hdr = [0u8; 2];
        std::fs::File::open(path)
            .and_then(|mut f| f.read_exact(&mut hdr))
            .is_ok_and(|()| &hdr == b"MZ")
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn find_node_exe(shim_dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let node_name = "node.exe";
    #[cfg(not(windows))]
    let node_name = "node";

    let local = shim_dir.join(node_name);
    if is_windows_pe_executable(&local) {
        return Some(local);
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(node_name);
        if is_windows_pe_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_js_script(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "js" | "mjs" | "cjs")
}

fn is_bare_node(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(name.as_str(), "node.exe" | "node")
}

fn expand_dp0(raw: &str, dir: &str) -> String {
    let sep = std::path::MAIN_SEPARATOR;
    let dir_sep = if dir.ends_with(sep) || dir.ends_with('/') || dir.ends_with('\\') {
        dir.to_owned()
    } else {
        format!("{dir}{sep}")
    };
    let mut out = raw.to_owned();
    for pat in [
        "%dp0%\\",
        "%~dp0%\\",
        "%~dp0\\",
        "%DP0%\\",
        "%~DP0%\\",
        "%~DP0\\",
        "%dp0%/",
        "%~dp0%/",
        "%~dp0/",
        "%DP0%/",
        "%~DP0%/",
        "%~DP0/",
    ] {
        out = out.replace(pat, &dir_sep);
    }
    for pat in ["%dp0%", "%~dp0%", "%DP0%", "%~DP0%", "%~dp0", "%~DP0"] {
        out = out.replace(pat, &dir_sep);
    }
    out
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
        let shim_dir = file.parent()?;
        let dir_str = shim_dir.to_string_lossy();
        let mut targets: Vec<String> = Vec::new();
        for caps in re.captures_iter(&text) {
            let target = expand_dp0(&caps[1], &dir_str);
            if target.contains('%') {
                continue;
            }
            if !Path::new(&target).is_absolute() {
                continue;
            }
            targets.push(target);
        }
        let has_script_target = targets.iter().any(|t| is_js_script(Path::new(t)));
        for target in &targets {
            let p = Path::new(target);
            if is_js_script(p) && p.is_file() {
                let node = find_node_exe(shim_dir)?;
                return Some(ResolvedCli {
                    file: node,
                    args: vec![target.clone()],
                    protocol: None,
                });
            }
        }
        for target in &targets {
            let p = Path::new(target);
            if is_js_script(p) || (has_script_target && is_bare_node(p)) {
                continue;
            }
            if let Some(found) = resolve_cli_command(p, depth + 1) {
                return Some(found);
            }
        }
        return None;
    }
    if matches!(ext.as_str(), "js" | "mjs" | "cjs") {
        let node = find_node_exe(file.parent()?)?;
        return Some(ResolvedCli {
            file: node,
            args: vec![file.to_string_lossy().into_owned()],
            protocol: None,
        });
    }
    if is_windows_pe_executable(file) {
        Some(ResolvedCli {
            file: file.to_path_buf(),
            args: Vec::new(),
            protocol: None,
        })
    } else {
        None
    }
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
        for candidate in [
            dir.join("claude.exe"),
            dir.join(&npm_rel),
            dir.join("claude.cmd"),
            dir.join("claude"),
        ] {
            if let Some(r) = resolve_cli_command(&candidate, 0) {
                return Some(r);
            }
        }
    }
    if let Some(ad) = appdata {
        let npm_dir = ad.join("npm");
        for candidate in [
            npm_dir.join("claude.exe"),
            npm_dir.join(&npm_rel),
            npm_dir.join("claude.cmd"),
        ] {
            if let Some(r) = resolve_cli_command(&candidate, 0) {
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

    #[test]
    fn resolves_npm_cmd_shim_to_node_exe_and_js_arg() {
        let dir = tempfile::tempdir().unwrap();
        let npm_dir = dir.path().join("npm");
        let js_path = npm_dir
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin")
            .join("codex.js");
        std::fs::create_dir_all(js_path.parent().unwrap()).unwrap();
        std::fs::write(&js_path, b"console.log('ok');\n").unwrap();
        #[cfg(windows)]
        let node_bin = npm_dir.join("node.exe");
        #[cfg(not(windows))]
        let node_bin = npm_dir.join("node");
        std::fs::write(&node_bin, b"MZ").unwrap();

        let cmd_path = npm_dir.join("codex.cmd");
        std::fs::write(
            &cmd_path,
            "@ECHO off\r\n\
            IF EXIST \"%dp0%\\node.exe\" (\r\n\
              SET \"_prog=%dp0%\\node.exe\"\r\n\
            )\r\n\
            \"%_prog%\" \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n",
        )
        .unwrap();

        let resolved = resolve_cli_command(&cmd_path, 0).expect("npm .cmd shim must resolve");
        assert_eq!(resolved.file, node_bin);
        assert_eq!(resolved.args, vec![js_path.to_string_lossy().into_owned()]);
    }

    #[test]
    fn rejects_raw_batch_cmd_without_pe_or_js_target() {
        let dir = tempfile::tempdir().unwrap();
        let raw_cmd = dir.path().join("raw.cmd");
        std::fs::write(&raw_cmd, "@echo off\r\necho hello\r\n").unwrap();
        assert!(resolve_cli_command(&raw_cmd, 0).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn rejects_posix_shebang_shim_and_accepts_mz_binary_without_ext() {
        let dir = tempfile::tempdir().unwrap();
        let posix = dir.path().join("codex");
        std::fs::write(&posix, b"#!/bin/sh\nexec node codex.js \"$@\"\n").unwrap();
        assert!(resolve_cli_command(&posix, 0).is_none());

        let mz_bin = dir.path().join("pe_no_ext");
        std::fs::write(&mz_bin, b"MZ\x90\x00").unwrap();
        let resolved = resolve_cli_command(&mz_bin, 0).expect("MZ binary must resolve");
        assert_eq!(resolved.file, mz_bin);
        assert!(resolved.args.is_empty());
    }

    #[test]
    fn find_claude_bin_in_prefers_npm_claude_exe_over_claude_cmd() {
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
        let js_fallback = npm_dir.join("claude.js");
        std::fs::write(&js_fallback, b"console.log('js');").unwrap();
        #[cfg(windows)]
        let node_bin = npm_dir.join("node.exe");
        #[cfg(not(windows))]
        let node_bin = npm_dir.join("node");
        std::fs::write(&node_bin, b"MZ").unwrap();
        std::fs::write(
            npm_dir.join("claude.cmd"),
            "\"%_prog%\" \"%dp0%\\claude.js\" %*\r\n",
        )
        .unwrap();

        let found = find_claude_bin_in(&[npm_dir], None).expect("must find claude.exe");
        assert_eq!(found.file, claude_bin);
        assert!(found.args.is_empty());
    }

    #[test]
    fn resolves_js_script_directly_to_node_exe_and_script_arg() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let node_bin = dir.path().join("node.exe");
        #[cfg(not(windows))]
        let node_bin = dir.path().join("node");
        std::fs::write(&node_bin, b"MZ").unwrap();

        let mjs = dir.path().join("runner.mjs");
        std::fs::write(&mjs, b"console.log('ok');").unwrap();
        let resolved = resolve_cli_command(&mjs, 0).expect("mjs must resolve to node");
        assert_eq!(resolved.file, node_bin);
        assert_eq!(resolved.args, vec![mjs.to_string_lossy().into_owned()]);
    }
}
