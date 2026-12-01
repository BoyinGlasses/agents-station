pub mod catalog;
pub mod detect_win32;
pub mod focus_launch;

use anyhow::{Result, bail};
use catalog::{HarnessCatalog, HarnessEntry, LaunchTarget};
use detect_win32::detect_builtin_harnesses;
use focus_launch::{Win32WindowLauncher, WindowLauncher, lookup_running_window};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use station_core::hooks_cli::{install_agent_hooks_with_data_dir, is_agent_hooked};
use station_core::http::HarnessApi;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HarnessStatus {
    RunningHooked,
    InstalledHooked,
    NeedsHook,
    NotInstalled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum LaunchOutcome {
    FocusedExisting { pid: u32 },
    LaunchedNew,
    NotInstalled,
}

#[derive(Debug, Clone, Serialize)]
pub struct HarnessView {
    pub id: String,
    pub label: String,
    pub hook_agent: Option<String>,
    pub status: HarnessStatus,
    pub custom: bool,
    pub target: Option<LaunchTarget>,
}

pub struct HarnessService<L: WindowLauncher> {
    catalog: Mutex<HarnessCatalog>,
    data_dir: Option<PathBuf>,
    builtins: Vec<HarnessEntry>,
    refresh_builtins: bool,
    launcher: L,
    bin_path: PathBuf,
    port: u16,
    settings_overrides: HashMap<String, PathBuf>,
}

impl HarnessService<Win32WindowLauncher> {
    pub fn new_win32(data_dir: PathBuf, bin_path: PathBuf, port: u16) -> Self {
        Self {
            catalog: Mutex::new(HarnessCatalog::load_or_default(&data_dir)),
            data_dir: Some(data_dir),
            builtins: detect_builtin_harnesses(),
            refresh_builtins: true,
            launcher: Win32WindowLauncher,
            bin_path,
            port,
            settings_overrides: HashMap::new(),
        }
    }
}

impl<L: WindowLauncher> HarnessService<L> {
    pub fn with_components(
        catalog: HarnessCatalog,
        builtins: Vec<HarnessEntry>,
        launcher: L,
        bin_path: PathBuf,
        port: u16,
        settings_overrides: HashMap<String, PathBuf>,
    ) -> Self {
        Self {
            catalog: Mutex::new(catalog),
            data_dir: None,
            builtins,
            refresh_builtins: false,
            launcher,
            bin_path,
            port,
            settings_overrides,
        }
    }

    fn entries(&self) -> Vec<HarnessEntry> {
        let builtins = if self.refresh_builtins {
            detect_builtin_harnesses()
        } else {
            self.builtins.clone()
        };
        let cat = self.catalog.lock().expect("catalog lock");
        cat.all_entries(builtins)
    }

    pub fn list(&self) -> Vec<HarnessView> {
        let running_snapshot = self.launcher.snapshot_running_windows();
        self.entries()
            .into_iter()
            .map(|e| {
                let installed = e.target.is_some();
                let hooked = match &e.hook_agent {
                    Some(agent) => {
                        let ov = self.settings_overrides.get(agent).map(PathBuf::as_path);
                        is_agent_hooked(agent, ov, self.port)
                    }
                    None => true,
                };
                let running = installed
                    && lookup_running_window(&running_snapshot, &e.process_names).is_some();
                let status = if !installed {
                    HarnessStatus::NotInstalled
                } else if !hooked {
                    HarnessStatus::NeedsHook
                } else if running {
                    HarnessStatus::RunningHooked
                } else {
                    HarnessStatus::InstalledHooked
                };
                HarnessView {
                    id: e.id,
                    label: e.label,
                    hook_agent: e.hook_agent,
                    status,
                    custom: e.custom,
                    target: e.target,
                }
            })
            .collect()
    }

    pub fn open(&self, id: &str) -> Result<LaunchOutcome> {
        let Some(entry) = self.entries().into_iter().find(|e| e.id == id) else {
            return Ok(LaunchOutcome::NotInstalled);
        };
        let Some(target) = &entry.target else {
            return Ok(LaunchOutcome::NotInstalled);
        };

        // Re-validate persisted custom targets before any hook install, focus, or ShellExecuteW call.
        if entry.custom {
            match target {
                LaunchTarget::Exe(p) | LaunchTarget::Shortcut(p) => {
                    let raw = p
                        .to_str()
                        .ok_or_else(|| anyhow::anyhow!("invalid custom executable path"))?;
                    validate_custom_executable_path(raw)?;
                }
                LaunchTarget::MsixAumid { .. } => {
                    bail!("custom MSIX AUMID targets are not allowed");
                }
            }
        }

        // Auto-hook preflight before focusing or launching the native GUI desktop app.
        if let Some(agent) = &entry.hook_agent {
            let ov = self.settings_overrides.get(agent).map(PathBuf::as_path);
            if !is_agent_hooked(agent, ov, self.port) {
                let _ = install_agent_hooks_with_data_dir(
                    agent,
                    ov,
                    self.data_dir.as_deref(),
                    &self.bin_path,
                    self.port,
                )?;
            }
        }

        if let Some((pid, hwnd)) = self.launcher.find_running_window(&entry.process_names) {
            self.launcher.focus_window(hwnd)?;
            return Ok(LaunchOutcome::FocusedExisting { pid });
        }

        self.launcher.launch_target(target)?;
        Ok(LaunchOutcome::LaunchedNew)
    }
}

impl<L: WindowLauncher> HarnessApi for HarnessService<L> {
    fn list_json(&self) -> Value {
        json!({ "ok": true, "harnesses": self.list() })
    }

    fn launch(&self, id: &str) -> Result<Value> {
        let outcome = self.open(id)?;
        Ok(json!({ "ok": true, "result": outcome }))
    }

    fn mutate_custom(&self, body: Value) -> Result<Value> {
        let op = body.get("op").and_then(Value::as_str).unwrap_or("upsert");
        let mut cat = self.catalog.lock().expect("catalog lock");
        match op {
            "remove" => {
                let id = body.get("id").and_then(Value::as_str).unwrap_or("");
                let removed = cat.remove_custom(id)?;
                Ok(json!({ "ok": removed }))
            }
            "upsert" => {
                let id = body
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                let label = body
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id.as_str())
                    .to_owned();
                if label.is_empty() || label.chars().any(char::is_control) || label.len() > 64 {
                    bail!("invalid custom harness label");
                }
                let hook_agent = match body
                    .get("hook_agent")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    None => None,
                    Some(a)
                        if matches!(a, "claude" | "codex" | "opencode" | "antigravity") =>
                    {
                        Some(a.to_owned())
                    }
                    Some(other) => bail!("unsupported hook_agent: {other}"),
                };
                let raw_path = body.get("path").and_then(Value::as_str).unwrap_or("");
                let (validated_path, default_procs) = validate_custom_executable_path(raw_path)?;
                let target = Some(
                    if validated_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                    {
                        LaunchTarget::Shortcut(validated_path)
                    } else {
                        LaunchTarget::Exe(validated_path)
                    },
                );
                let explicit_procs: Vec<String> = body
                    .get("process_names")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let process_names = if explicit_procs.is_empty() {
                    default_procs
                } else {
                    explicit_procs
                };
                cat.upsert_custom(HarnessEntry {
                    id,
                    label,
                    hook_agent,
                    target,
                    custom: true,
                    process_names,
                })?;
                Ok(json!({ "ok": true }))
            }
            other => bail!("unknown op: {other}"),
        }
    }
}

/// Validates a custom harness executable path before persisting or launching it.
/// Rejects UNC/device paths (`\\...`, `//...`), URI schemes (`://`), shell commands /
/// non-absolute paths, `..` traversal, non-`.exe`/`.lnk` extensions, and missing/non-file paths.
/// Returns the validated `PathBuf` and default `process_names` (`vec![file_name]`).
pub fn validate_custom_executable_path(raw: &str) -> Result<(PathBuf, Vec<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("executable path is empty");
    }
    if trimmed.chars().any(char::is_control) {
        bail!("executable path contains control characters");
    }
    if trimmed.starts_with("\\\\")
        || trimmed.starts_with("//")
        || trimmed.starts_with("\\/")
        || trimmed.starts_with("/\\")
    {
        bail!("UNC and device paths are not allowed: {trimmed}");
    }
    if trimmed.contains("://") {
        bail!("URI schemes are not allowed: {trimmed}");
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        bail!("executable path must be absolute: {trimmed}");
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut comps = path.components();
        match comps.next() {
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)) => {}
            _ => bail!("executable path must be on a local drive: {trimmed}"),
        }
        if !matches!(comps.next(), Some(Component::RootDir)) {
            bail!("executable path must be absolute: {trimmed}");
        }
    }
    for comp in path.components() {
        match comp {
            std::path::Component::ParentDir => {
                bail!("parent directory traversal is not allowed: {trimmed}");
            }
            std::path::Component::Normal(seg) => {
                if seg.to_string_lossy().contains(':') {
                    bail!("alternate data streams are not allowed: {trimmed}");
                }
            }
            _ => {}
        }
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !ext.eq_ignore_ascii_case("exe") && !ext.eq_ignore_ascii_case("lnk") {
        bail!("executable must have a .exe or .lnk extension: {trimmed}");
    }
    let meta = std::fs::metadata(&path)
        .map_err(|_| anyhow::anyhow!("executable file does not exist: {trimmed}"))?;
    if !meta.is_file() {
        bail!("executable path is not a file: {trimmed}");
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| anyhow::anyhow!("invalid executable file name: {trimmed}"))?
        .to_owned();
    let mut procs = Vec::new();
    if ext.eq_ignore_ascii_case("lnk")
        && let Some(target_exe) = extract_lnk_target_exe_name(&path)
    {
        procs.push(target_exe);
    }
    if procs.is_empty() {
        procs.push(file_name);
    }
    Ok((path, procs))
}

/// Best-effort binary `.lnk` target `.exe` extractor (pure Rust, zero PowerShell).
/// Scans both ASCII and UTF-16LE runs inside the ShellLink file for an embedded `.exe` path.
fn extract_lnk_target_exe_name(lnk_path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(lnk_path).ok()?;
    let scan_text = |text: &str| -> Option<String> {
        for chunk in text.split(|c: char| c == '\0' || c.is_control() || c == '"') {
            let trimmed = chunk.trim();
            if trimmed.len() < 5 {
                continue;
            }
            if let Some(pos) = trimmed.to_ascii_lowercase().find(".exe") {
                let candidate = &trimmed[..pos + 4];
                if let Some(base) = candidate
                    .rsplit(['\\', '/'])
                    .next()
                    .filter(|s| s.len() > 4 && s.chars().all(|c| !c.is_control()))
                {
                    return Some(base.to_owned());
                }
            }
        }
        None
    };
    let ascii = String::from_utf8_lossy(&bytes);
    if let Some(found) = scan_text(&ascii) {
        return Some(found);
    }
    for slice in [&bytes[..], bytes.get(1..).unwrap_or(&[])] {
        let u16s: Vec<u16> = slice
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let wide = String::from_utf16_lossy(&u16s);
        if let Some(found) = scan_text(&wide) {
            return Some(found);
        }
    }
    None
}

pub fn launcher_ready() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use station_core::http::{AppState, build_router};
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    #[derive(Default)]
    struct MockLauncher {
        running: Mutex<HashMap<String, (u32, isize)>>,
        focused: Mutex<Vec<isize>>,
        launched: Mutex<Vec<LaunchTarget>>,
    }

    impl WindowLauncher for MockLauncher {
        fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
            self.running.lock().unwrap().clone()
        }

        fn focus_window(&self, hwnd: isize) -> Result<()> {
            self.focused.lock().unwrap().push(hwnd);
            Ok(())
        }

        fn launch_target(&self, target: &LaunchTarget) -> Result<()> {
            self.launched.lock().unwrap().push(target.clone());
            Ok(())
        }
    }

    #[tokio::test]
    async fn auto_hooks_focuses_existing_launches_new_and_blocks_spoofed_origin() {
        let dir = tempfile::tempdir().unwrap();
        let agy_hooks = dir.path().join("agy-hooks.json");
        let mut overrides = HashMap::new();
        overrides.insert("antigravity".to_owned(), agy_hooks.clone());

        let builtins = vec![
            HarnessEntry {
                id: "antigravity".to_owned(),
                label: "Antigravity".to_owned(),
                hook_agent: Some("antigravity".to_owned()),
                target: Some(LaunchTarget::Exe(PathBuf::from("C:/Apps/Antigravity.exe"))),
                custom: false,
                process_names: vec!["Antigravity.exe".to_owned()],
            },
            HarnessEntry {
                id: "missing".to_owned(),
                label: "Missing".to_owned(),
                hook_agent: None,
                target: None,
                custom: false,
                process_names: vec![],
            },
        ];

        let mock = Arc::new(MockLauncher::default());
        struct ArcLauncher(Arc<MockLauncher>);
        impl WindowLauncher for ArcLauncher {
            fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
                self.0.snapshot_running_windows()
            }
            fn focus_window(&self, hwnd: isize) -> Result<()> {
                self.0.focus_window(hwnd)
            }
            fn launch_target(&self, t: &LaunchTarget) -> Result<()> {
                self.0.launch_target(t)
            }
        }

        let svc = Arc::new(HarnessService::with_components(
            HarnessCatalog::load_or_default(dir.path()),
            builtins,
            ArcLauncher(mock.clone()),
            PathBuf::from("D:/app/agents-station.exe"),
            4310,
            overrides,
        ));

        // 1. Not hooked & not running -> auto-installs hook + launches new
        assert_eq!(svc.list()[0].status, HarnessStatus::NeedsHook);
        assert_eq!(svc.open("antigravity").unwrap(), LaunchOutcome::LaunchedNew);
        assert!(is_agent_hooked("antigravity", Some(&agy_hooks), 4310));
        assert_eq!(mock.launched.lock().unwrap().len(), 1);
        assert_eq!(mock.focused.lock().unwrap().len(), 0);

        // 2. Already running -> focuses existing window, does NOT launch new
        mock.running
            .lock()
            .unwrap()
            .insert("antigravity.exe".to_owned(), (4242, 999));
        assert_eq!(svc.list()[0].status, HarnessStatus::RunningHooked);
        assert_eq!(
            svc.open("antigravity").unwrap(),
            LaunchOutcome::FocusedExisting { pid: 4242 }
        );
        assert_eq!(mock.focused.lock().unwrap().as_slice(), &[999]);
        assert_eq!(mock.launched.lock().unwrap().len(), 1);

        // 3. Uninstalled -> NotInstalled without panic
        assert_eq!(svc.open("missing").unwrap(), LaunchOutcome::NotInstalled);

        // 4. HTTP POST /api/harnesses/launch with spoofed Origin -> 403 and never invokes launcher
        let app_state = Arc::new(AppState::new(dir.path().to_path_buf(), Some(svc)).unwrap());
        let router = build_router(app_state);
        let req = Request::builder()
            .method("POST")
            .uri("/api/harnesses/launch")
            .header("host", "127.0.0.1:4310")
            .header("origin", "https://evil.com")
            .header("content-type", "application/json")
            .body(Body::from(json!({"id": "antigravity"}).to_string()))
            .unwrap();
        let resp = router.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        assert_eq!(mock.focused.lock().unwrap().len(), 1);
        assert_eq!(mock.launched.lock().unwrap().len(), 1);
    }

    #[test]
    fn custom_harness_rejects_unsafe_paths_and_populates_process_names() {
        let dir = tempfile::tempdir().unwrap();
        let svc = HarnessService::with_components(
            HarnessCatalog::load_or_default(dir.path()),
            vec![],
            MockLauncher::default(),
            PathBuf::from("D:/app/agents-station.exe"),
            4310,
            HashMap::new(),
        );

        for bad in ["\\\\evil\\share\\p.exe", "cmd.exe", "https://evil.com"] {
            let res = svc.mutate_custom(json!({
                "op": "upsert",
                "id": "badapp",
                "label": "Bad App",
                "path": bad,
            }));
            assert!(res.is_err(), "expected mutate_custom to reject {bad}");
        }

        let temp_exe = dir.path().join("temp.exe");
        std::fs::write(&temp_exe, b"MZ").unwrap();
        let res = svc.mutate_custom(json!({
            "op": "upsert",
            "id": "goodapp",
            "label": "Good App",
            "path": temp_exe.to_string_lossy().to_string(),
        }));
        assert!(res.is_ok(), "expected mutate_custom to accept existing .exe: {res:?}");
        let entries = svc.entries();
        let entry = entries.iter().find(|e| e.id == "goodapp").unwrap();
        assert_eq!(entry.process_names, vec!["temp.exe".to_owned()]);
    }

    #[test]
    fn validate_custom_executable_path_enforces_local_exe_and_lnk_only() {
        let dir = tempfile::tempdir().unwrap();
        let temp_exe = dir.path().join("temp.exe");
        std::fs::write(&temp_exe, b"MZ").unwrap();
        let temp_lnk = dir.path().join("shortcut.lnk");
        std::fs::write(&temp_lnk, b"L").unwrap();
        let temp_bat = dir.path().join("evil.bat");
        std::fs::write(&temp_bat, b"@echo hi").unwrap();
        let dir_exe = dir.path().join("folder.exe");
        std::fs::create_dir(&dir_exe).unwrap();
        let missing_exe = dir.path().join("missing.exe");

        for bad in [
            "",
            "\\\\evil\\share\\p.exe",
            "//evil/share/p.exe",
            "cmd.exe",
            "powershell.exe -c whoami",
            "https://evil.com",
            "file:///C:/Windows/System32/cmd.exe",
            temp_bat.to_str().unwrap(),
            dir_exe.to_str().unwrap(),
            missing_exe.to_str().unwrap(),
        ] {
            assert!(
                validate_custom_executable_path(bad).is_err(),
                "expected Err for {bad}"
            );
        }

        let (p, procs) = validate_custom_executable_path(temp_exe.to_str().unwrap()).unwrap();
        assert_eq!(p, temp_exe);
        assert_eq!(procs, vec!["temp.exe".to_owned()]);

        let (p_lnk, procs_lnk) =
            validate_custom_executable_path(temp_lnk.to_str().unwrap()).unwrap();
        assert_eq!(p_lnk, temp_lnk);
        assert_eq!(procs_lnk, vec!["shortcut.lnk".to_owned()]);
    }

    #[test]
    fn rejects_ntfs_ads_mixed_slash_and_persisted_invalid_custom_targets_in_open() {
        let dir = tempfile::tempdir().unwrap();
        let base_file = dir.path().join("note.txt");
        std::fs::write(&base_file, b"hello").unwrap();

        // Create a real NTFS Alternate Data Stream if supported so metadata().is_file() would succeed
        let ads_str = format!("{}:evil.exe", base_file.to_string_lossy());
        let _ = std::fs::write(&ads_str, b"MZ");

        for bad in [
            ads_str.as_str(),
            "\\/evil\\share\\p.exe",
            "/\\evil\\share\\p.exe",
        ] {
            assert!(
                validate_custom_executable_path(bad).is_err(),
                "expected Err for {bad}"
            );
        }

        // Persist a tampered harnesses.json directly (bypassing mutate_custom) and verify open() blocks it
        let tampered_json = json!({
            "custom": [
                {
                    "id": "tampered_unc",
                    "label": "Tampered UNC",
                    "hook_agent": null,
                    "target": { "kind": "exe", "value": "\\\\evil\\share\\p.exe" },
                    "custom": true,
                    "process_names": ["p.exe"]
                },
                {
                    "id": "tampered_ads",
                    "label": "Tampered ADS",
                    "hook_agent": null,
                    "target": { "kind": "exe", "value": ads_str },
                    "custom": true,
                    "process_names": ["evil.exe"]
                }
            ]
        });
        std::fs::write(
            dir.path().join("harnesses.json"),
            serde_json::to_string_pretty(&tampered_json).unwrap(),
        )
        .unwrap();

        let mock = Arc::new(MockLauncher::default());
        struct ArcL(Arc<MockLauncher>);
        impl WindowLauncher for ArcL {
            fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
                self.0.snapshot_running_windows()
            }
            fn focus_window(&self, hwnd: isize) -> Result<()> {
                self.0.focus_window(hwnd)
            }
            fn launch_target(&self, t: &LaunchTarget) -> Result<()> {
                self.0.launch_target(t)
            }
        }

        let svc = HarnessService::with_components(
            HarnessCatalog::load_or_default(dir.path()),
            vec![],
            ArcL(mock.clone()),
            PathBuf::from("D:/app/agents-station.exe"),
            4310,
            HashMap::new(),
        );

        assert!(svc.open("tampered_unc").is_err());
        assert!(svc.open("tampered_ads").is_err());
        assert!(mock.launched.lock().unwrap().is_empty());
    }

    #[test]
    fn list_invokes_snapshot_running_windows_once_regardless_of_catalog_length() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingLauncher {
            snapshot_calls: AtomicUsize,
            find_calls: AtomicUsize,
            snapshot: HashMap<String, (u32, isize)>,
        }

        impl WindowLauncher for CountingLauncher {
            fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
                self.snapshot_calls.fetch_add(1, Ordering::SeqCst);
                self.snapshot.clone()
            }

            fn find_running_window(&self, process_names: &[String]) -> Option<(u32, isize)> {
                self.find_calls.fetch_add(1, Ordering::SeqCst);
                let snap = self.snapshot_running_windows();
                process_names
                    .iter()
                    .find_map(|p| snap.get(&p.to_ascii_lowercase()).copied())
            }

            fn focus_window(&self, _hwnd: isize) -> Result<()> {
                Ok(())
            }

            fn launch_target(&self, _target: &LaunchTarget) -> Result<()> {
                Ok(())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let builtins = vec![
            HarnessEntry {
                id: "claude".to_owned(),
                label: "Claude".to_owned(),
                hook_agent: None,
                target: Some(LaunchTarget::Exe(PathBuf::from("C:/Apps/Claude.exe"))),
                custom: false,
                process_names: vec!["Claude.exe".to_owned()],
            },
            HarnessEntry {
                id: "codex".to_owned(),
                label: "Codex".to_owned(),
                hook_agent: None,
                target: Some(LaunchTarget::Exe(PathBuf::from("C:/Apps/Codex.exe"))),
                custom: false,
                process_names: vec!["Codex.exe".to_owned()],
            },
            HarnessEntry {
                id: "opencode".to_owned(),
                label: "OpenCode".to_owned(),
                hook_agent: None,
                target: Some(LaunchTarget::Exe(PathBuf::from("C:/Apps/OpenCode.exe"))),
                custom: false,
                process_names: vec!["OpenCode.exe".to_owned()],
            },
            HarnessEntry {
                id: "zcode".to_owned(),
                label: "ZCode".to_owned(),
                hook_agent: None,
                target: Some(LaunchTarget::Exe(PathBuf::from("C:/Apps/ZCode.exe"))),
                custom: false,
                process_names: vec!["ZCode.exe".to_owned()],
            },
            HarnessEntry {
                id: "antigravity".to_owned(),
                label: "Antigravity".to_owned(),
                hook_agent: None,
                target: None,
                custom: false,
                process_names: vec!["Antigravity.exe".to_owned()],
            },
        ];

        let mut running = HashMap::new();
        running.insert("claude.exe".to_owned(), (1001, 0xAA));
        running.insert("zcode.exe".to_owned(), (2002, 0xBB));

        let launcher = Arc::new(CountingLauncher {
            snapshot_calls: AtomicUsize::new(0),
            find_calls: AtomicUsize::new(0),
            snapshot: running,
        });
        struct ArcCounting(Arc<CountingLauncher>);
        impl WindowLauncher for ArcCounting {
            fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
                self.0.snapshot_running_windows()
            }
            fn find_running_window(&self, p: &[String]) -> Option<(u32, isize)> {
                self.0.find_running_window(p)
            }
            fn focus_window(&self, hwnd: isize) -> Result<()> {
                self.0.focus_window(hwnd)
            }
            fn launch_target(&self, t: &LaunchTarget) -> Result<()> {
                self.0.launch_target(t)
            }
        }

        let svc = HarnessService::with_components(
            HarnessCatalog::load_or_default(dir.path()),
            builtins,
            ArcCounting(launcher.clone()),
            PathBuf::from("D:/app/agents-station.exe"),
            4310,
            HashMap::new(),
        );

        let views = svc.list();
        assert_eq!(views.len(), 5);
        assert_eq!(
            launcher.snapshot_calls.load(Ordering::SeqCst),
            1,
            "list() must invoke snapshot_running_windows exactly ONCE regardless of catalog size"
        );
        assert_eq!(
            launcher.find_calls.load(Ordering::SeqCst),
            0,
            "list() must NOT call per-harness find_running_window"
        );
        assert_eq!(views[0].status, HarnessStatus::RunningHooked);
        assert_eq!(views[1].status, HarnessStatus::InstalledHooked);
        assert_eq!(views[2].status, HarnessStatus::InstalledHooked);
        assert_eq!(views[3].status, HarnessStatus::RunningHooked);
        assert_eq!(views[4].status, HarnessStatus::NotInstalled);
    }

    #[test]
    fn custom_lnk_resolves_target_exe_and_excludes_cli_claude() {
        let dir = tempfile::tempdir().unwrap();
        let lnk = dir.path().join("MyApp.lnk");
        // Synthetic LNK payload embedding a local target path `C:\Apps\MyCustomApp.exe`
        let mut payload = vec![0x4C, 0x00, 0x00, 0x00]; // LNK header magic
        payload.extend_from_slice(b"\x00\x00C:\\Apps\\MyCustomApp.exe\x00");
        std::fs::write(&lnk, payload).unwrap();

        let (_, procs) = validate_custom_executable_path(lnk.to_str().unwrap()).unwrap();
        assert!(
            procs.iter().any(|p| p.eq_ignore_ascii_case("MyCustomApp.exe")),
            "expected .lnk target exe in process_names, got {procs:?}"
        );

        let builtins = detect_win32::detect_builtin_harnesses();
        let agy = builtins.iter().find(|h| h.id == "antigravity").unwrap();
        assert!(
            agy.process_names
                .iter()
                .any(|p| p.eq_ignore_ascii_case("Antigravity IDE.exe")),
            "Antigravity must match Antigravity IDE.exe, got {:?}",
            agy.process_names
        );
        // CLI claude.exe under npm/node_modules must NOT be treated as Claude Desktop GUI
        assert!(
            !focus_launch::is_desktop_process_match(
                "claude.exe",
                Some("C:\\Users\\u\\AppData\\Roaming\\npm\\claude.exe")
            ),
            "npm CLI claude.exe must be excluded from Claude Desktop matching"
        );
    }

    #[test]
    fn extract_lnk_target_finds_odd_offset_utf16le_exe() {
        let dir = tempfile::tempdir().unwrap();
        let lnk = dir.path().join("OddOffset.lnk");
        let mut payload = vec![0x4C, 0x00, 0x00, 0x00, 0x7F]; // odd byte misalignment before UTF-16LE
        let wide: Vec<u16> = "C:\\Apps\\OddAligned.exe\0".encode_utf16().collect();
        for u in wide {
            payload.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&lnk, payload).unwrap();
        let exe = extract_lnk_target_exe_name(&lnk);
        assert_eq!(
            exe.as_deref(),
            Some("OddAligned.exe"),
            "extract_lnk_target_exe_name must scan odd UTF-16LE byte alignments too"
        );
    }
}
