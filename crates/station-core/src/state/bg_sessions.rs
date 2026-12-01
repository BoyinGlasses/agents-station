use crate::state::git::CREATE_NO_WINDOW;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PROBE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgProbeResult {
    pub supported: bool,
    pub version: Option<String>,
}

fn run_claude_probe(bin: &Path, prefix_args: &[String], arg: &str) -> String {
    let mut cmd = Command::new(bin);
    cmd.args(prefix_args)
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        return String::new();
    };
    let out_h = child.stdout.take().map(|o| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = o.take(MAX_PROBE_BYTES).read_to_end(&mut b);
            b
        })
    });
    let err_h = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = e.take(MAX_PROBE_BYTES).read_to_end(&mut b);
            b
        })
    });
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = out_h {
                    let _ = h.join();
                }
                if let Some(h) = err_h {
                    let _ = h.join();
                }
                return String::new();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let out_bytes = out_h.and_then(|h| h.join().ok()).unwrap_or_default();
    let s = String::from_utf8_lossy(&out_bytes).into_owned();
    if !s.trim().is_empty() {
        return s;
    }
    let err_bytes = err_h.and_then(|h| h.join().ok()).unwrap_or_default();
    String::from_utf8_lossy(&err_bytes).into_owned()
}

pub fn probe_claude_bg(bin: &Path) -> BgProbeResult {
    probe_claude_bg_with_args(bin, &[])
}

pub fn probe_claude_bg_with_args(bin: &Path, prefix_args: &[String]) -> BgProbeResult {
    let help = run_claude_probe(bin, prefix_args, "--help");
    let ver_out = run_claude_probe(bin, prefix_args, "--version");
    BgProbeResult {
        supported: has_bg(&help),
        version: version_of(&ver_out),
    }
}

pub const HOLD_S: u64 = 24 * 3600;

pub fn has_bg(help: &str) -> bool {
    static BG_RE: OnceLock<Regex> = OnceLock::new();
    static AGENTS_RE: OnceLock<Regex> = OnceLock::new();
    let bg = BG_RE.get_or_init(|| Regex::new(r"(^|\s)--bg\b").unwrap());
    let ag = AGENTS_RE.get_or_init(|| Regex::new(r"(?m)^\s+agents\b").unwrap());
    bg.is_match(help) && ag.is_match(help)
}

pub fn version_of(out: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(\d+\.\d+\.\d+)").unwrap());
    re.captures(out).map(|c| c[1].to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundedInfo {
    pub id: String,
    pub copy: bool,
}

pub fn parse_backgrounded(out: &str) -> Option<BackgroundedInfo> {
    static BG_RE: OnceLock<Regex> = OnceLock::new();
    static COPY_RE: OnceLock<Regex> = OnceLock::new();
    let bg = BG_RE.get_or_init(|| Regex::new(r"(?i)backgrounded\s+·\s+([0-9a-f]{6,16})\b").unwrap());
    let cp = COPY_RE.get_or_init(|| Regex::new(r"(?i)started a copy as\s+[0-9a-f]{6,16}").unwrap());
    let caps = bg.captures(out)?;
    Some(BackgroundedInfo {
        id: caps[1].to_owned(),
        copy: cp.is_match(out),
    })
}

pub fn bg_refusal(out: &str) -> &'static str {
    let low = out.to_ascii_lowercase();
    if low.contains("workspace not trusted") || low.contains("not trusted") {
        "untrusted"
    } else {
        "failed"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgPhaseView {
    pub phase: &'static str,
    pub wait: Option<String>,
}

pub fn bg_phase(row: Option<&Value>) -> BgPhaseView {
    let Some(obj) = row.and_then(Value::as_object) else {
        return BgPhaseView { phase: "gone", wait: None };
    };
    let st = obj.get("state").and_then(Value::as_str).unwrap_or("");
    let wait = obj.get("waitingFor").and_then(Value::as_str).map(str::to_owned);
    match st {
        "failed" => BgPhaseView { phase: "fail", wait: None },
        "stopped" => BgPhaseView { phase: "stopped", wait: None },
        "done" => BgPhaseView { phase: "done", wait: None },
        "blocked" => BgPhaseView { phase: "wait", wait },
        _ if obj.get("status").and_then(Value::as_str) == Some("waiting") => {
            BgPhaseView { phase: "wait", wait }
        }
        _ => BgPhaseView { phase: "work", wait: None },
    }
}

pub fn parse_agents(out: &str) -> Vec<Value> {
    let Some(i) = out.find('[') else {
        return Vec::new();
    };
    let Some(j) = out.rfind(']') else {
        return Vec::new();
    };
    if j < i {
        return Vec::new();
    }
    serde_json::from_str::<Vec<Value>>(&out[i..=j])
        .unwrap_or_default()
        .into_iter()
        .filter(Value::is_object)
        .collect()
}

pub fn bg_settings(port: u16, send_cmd: &str) -> String {
    let bind = format!("{send_cmd} http://127.0.0.1:{port}/hook/bind --async --job");
    let perm = format!("{send_cmd} http://127.0.0.1:{port}/hook/permission?long=1 --wait {HOLD_S}");
    let ask = format!("{send_cmd} http://127.0.0.1:{port}/hook/question?long=1 --wait {HOLD_S}");
    json!({
        "worktree": { "bgIsolation": "none" },
        "hooks": {
            "SessionStart": [{ "hooks": [{ "type": "command", "command": bind, "timeout": 5 }] }],
            "PermissionRequest": [{ "hooks": [{ "type": "command", "command": perm, "timeout": HOLD_S + 10 }] }],
            "PreToolUse": [{ "matcher": "AskUserQuestion|ExitPlanMode", "hooks": [{ "type": "command", "command": ask, "timeout": HOLD_S + 10 }] }]
        }
    })
    .to_string()
}

pub fn print_settings(port: u16, task_id: &str, send_cmd: &str) -> String {
    let cmd = format!("{send_cmd} http://127.0.0.1:{port}/hook/bind?task={task_id} --async --job");
    json!({
        "hooks": {
            "SessionStart": [{ "hooks": [{ "type": "command", "command": cmd, "timeout": 5 }] }]
        }
    })
    .to_string()
}

pub fn is_valid_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn run_claude_cmd(
    bin: &Path,
    args: &[String],
    cwd: Option<&Path>,
    env: &[(String, String)],
    timeout: Duration,
) -> (i32, String, String) {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        return (1, String::new(), String::new());
    };
    let out_h = child.stdout.take().map(|o| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = o.take(4 * MAX_PROBE_BYTES).read_to_end(&mut b);
            b
        })
    });
    let err_h = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = e.take(4 * MAX_PROBE_BYTES).read_to_end(&mut b);
            b
        })
    });
    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(1),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break 1;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break 1;
            }
        }
    };
    let out = String::from_utf8_lossy(&out_h.and_then(|h| h.join().ok()).unwrap_or_default())
        .into_owned();
    let err = String::from_utf8_lossy(&err_h.and_then(|h| h.join().ok()).unwrap_or_default())
        .into_owned();
    (code, out, err)
}

pub fn list_claude_bg(bin: &Path, env: &[(String, String)]) -> Vec<Value> {
    list_claude_bg_with_args(bin, &[], env)
}

pub fn list_claude_bg_with_args(
    bin: &Path,
    prefix_args: &[String],
    env: &[(String, String)],
) -> Vec<Value> {
    let mut args = prefix_args.to_vec();
    args.extend(["agents".into(), "--json".into(), "--all".into()]);
    let (code, out, _) = run_claude_cmd(bin, &args, None, env, Duration::from_secs(20));
    if code != 0 {
        return Vec::new();
    }
    parse_agents(&out)
}

pub fn stop_claude_bg(bin: &Path, job_id: &str, env: &[(String, String)]) -> bool {
    stop_claude_bg_with_args(bin, &[], job_id, env)
}

pub fn stop_claude_bg_with_args(
    bin: &Path,
    prefix_args: &[String],
    job_id: &str,
    env: &[(String, String)],
) -> bool {
    if !is_valid_job_id(job_id) {
        return false;
    }
    let mut args = prefix_args.to_vec();
    args.extend(["stop".into(), job_id.to_owned()]);
    let (code, _, _) = run_claude_cmd(bin, &args, None, env, Duration::from_secs(15));
    code == 0
}

#[cfg(windows)]
pub fn post_wm_close_pid(pid: u32) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };

    struct Target {
        pid: u32,
        sent: AtomicBool,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let tgt = unsafe { &*(lparam as *const Target) };
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut win_pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut win_pid) };
        if win_pid == tgt.pid && unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0 {
            tgt.sent.store(true, Ordering::Relaxed);
        }
        1
    }
    if pid == 0 {
        return false;
    }
    let tgt = Target {
        pid,
        sent: AtomicBool::new(false),
    };
    unsafe { EnumWindows(Some(enum_cb), (&raw const tgt) as LPARAM) };
    tgt.sent.load(Ordering::Relaxed)
}

#[cfg(not(windows))]
pub fn post_wm_close_pid(_pid: u32) -> bool {
    false
}

pub fn park_for_phone<F>(
    sid: &str,
    claude_config_dir: Option<&Path>,
    pin_dir: &Path,
    close_window: F,
) -> std::result::Result<(), &'static str>
where
    F: FnOnce() -> bool,
{
    if !is_valid_job_id(sid) {
        return Err("invalid_sid");
    }
    if std::fs::create_dir_all(pin_dir).is_err() {
        return Err("io_failed");
    }
    let pin_file = pin_dir.join(sid);
    let body = match claude_config_dir {
        Some(dir) => format!("{}\n", dir.display()),
        None => "\n".to_owned(),
    };
    if crate::atomic::write_bytes_atomic(&pin_file, body.as_bytes()).is_err() {
        return Err("io_failed");
    }
    if !close_window() {
        let _ = std::fs::remove_file(&pin_file);
        return Err("close_failed");
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgWatcherEvent {
    SidBound { task_id: String, sid: String },
    Phase { task_id: String, phase: &'static str, wait: Option<String> },
    Ended { task_id: String, status: &'static str, error: Option<String> },
}

#[derive(Debug, Clone)]
pub struct BgWatchedJob {
    pub task_id: String,
    pub job_id: String,
    pub sid: Option<String>,
    pub started_at: u64,
    pub last_phase: Option<&'static str>,
    pub last_wait: Option<String>,
}

#[derive(Debug, Default)]
pub struct BgSessionWatcher {
    jobs: std::collections::HashMap<String, BgWatchedJob>,
}

impl BgSessionWatcher {
    pub fn track(&mut self, task_id: String, job_id: String, started_at: u64) {
        self.jobs.insert(
            task_id.clone(),
            BgWatchedJob {
                task_id,
                job_id,
                sid: None,
                started_at,
                last_phase: None,
                last_wait: None,
            },
        );
    }

    pub fn remove(&mut self, task_id: &str) {
        self.jobs.remove(task_id);
    }

    pub fn job_id_of(&self, task_id: &str) -> Option<String> {
        self.jobs.get(task_id).map(|j| j.job_id.clone())
    }

    pub fn untrack(&mut self, task_id: &str) -> Option<String> {
        self.jobs.remove(task_id).map(|j| j.job_id)
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub fn poll_rows(&mut self, rows: &[Value], now_ms: u64) -> Vec<BgWatcherEvent> {
        let mut events = Vec::new();
        let mut to_remove = Vec::new();
        for job in self.jobs.values_mut() {
            let row = rows
                .iter()
                .find(|r| r.get("id").and_then(Value::as_str) == Some(job.job_id.as_str()));
            if let Some(sid) = row
                .and_then(|r| r.get("sessionId").and_then(Value::as_str))
                .filter(|s| !s.is_empty())
                && job.sid.is_none()
            {
                job.sid = Some(sid.to_owned());
                events.push(BgWatcherEvent::SidBound {
                    task_id: job.task_id.clone(),
                    sid: sid.to_owned(),
                });
            }
            let view = bg_phase(row);
            match view.phase {
                "gone" => {
                    if now_ms.saturating_sub(job.started_at) > 60_000 {
                        events.push(BgWatcherEvent::Ended {
                            task_id: job.task_id.clone(),
                            status: "failed",
                            error: Some("gone".to_owned()),
                        });
                        to_remove.push(job.task_id.clone());
                    }
                }
                "done" => {
                    if now_ms.saturating_sub(job.started_at) > 20_000 {
                        events.push(BgWatcherEvent::Ended {
                            task_id: job.task_id.clone(),
                            status: "done",
                            error: None,
                        });
                        to_remove.push(job.task_id.clone());
                    }
                }
                "fail" => {
                    events.push(BgWatcherEvent::Ended {
                        task_id: job.task_id.clone(),
                        status: "failed",
                        error: Some("failed".to_owned()),
                    });
                    to_remove.push(job.task_id.clone());
                }
                "stopped" => {
                    events.push(BgWatcherEvent::Ended {
                        task_id: job.task_id.clone(),
                        status: "stopped",
                        error: None,
                    });
                    to_remove.push(job.task_id.clone());
                }
                phase => {
                    if job.last_phase != Some(phase) || job.last_wait != view.wait {
                        job.last_phase = Some(phase);
                        job.last_wait = view.wait.clone();
                        events.push(BgWatcherEvent::Phase {
                            task_id: job.task_id.clone(),
                            phase,
                            wait: view.wait,
                        });
                    }
                }
            }
        }
        for id in to_remove {
            self.jobs.remove(&id);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn park_for_phone_writes_pin_and_rolls_back_on_close_failure() {
        let dir = tempfile::tempdir().unwrap();
        let pin_dir = dir.path().join("pins");
        let acct_dir = dir.path().join("acct-work");
        park_for_phone("sess-1", Some(&acct_dir), &pin_dir, || true).unwrap();
        let content = std::fs::read_to_string(pin_dir.join("sess-1")).unwrap();
        assert!(content.contains("acct-work"));
        let err = park_for_phone("sess-2", None, &pin_dir, || false);
        assert!(err.is_err());
        assert!(!pin_dir.join("sess-2").exists());

        let mut watcher = BgSessionWatcher::default();
        watcher.track("t1".into(), "job1".into(), 1_000);
        let evs = watcher.poll_rows(
            &[json!({ "id": "job1", "sessionId": "sid-abc", "state": "blocked", "waitingFor": "permission" })],
            5_000,
        );
        assert!(evs.contains(&BgWatcherEvent::SidBound { task_id: "t1".into(), sid: "sid-abc".into() }));
        assert!(evs.contains(&BgWatcherEvent::Phase {
            task_id: "t1".into(),
            phase: "wait",
            wait: Some("permission".into()),
        }));
    }

    #[test]
    fn parses_bg_help_output_phases_and_settings() {
        assert!(has_bg("Usage:\n  --bg  run in background\nCommands:\n  agents  list"));
        assert_eq!(version_of("2.1.316 (Claude Code)").as_deref(), Some("2.1.316"));
        assert_eq!(
            parse_backgrounded("Session backgrounded · ab12cd34 (started a copy as ef567890)"),
            Some(BackgroundedInfo { id: "ab12cd34".into(), copy: true })
        );
        assert_eq!(bg_refusal("Workspace not trusted"), "untrusted");
        assert_eq!(bg_phase(Some(&json!({ "state": "blocked", "waitingFor": "permission" }))).phase, "wait");
        assert_eq!(parse_agents("noise [{\"id\":\"a1\"}] tail").len(), 1);
        assert!(bg_settings(4310, "agents-station hook").contains("/hook/bind"));
    }

    #[test]
    fn bg_with_args_helpers_prepend_script_arg_for_resolved_cli() {
        let dir = tempfile::tempdir().unwrap();
        let js_path = dir.path().join("fake-claude.js");
        let log_path = dir.path().join("invocations.log");
        std::fs::write(
            &js_path,
            format!(
                "const fs = require('fs');\n\
                 fs.appendFileSync({}, process.argv.slice(2).join(' ') + '\\n');\n\
                 const cmd = process.argv[2] || '';\n\
                 if (cmd === '--help') console.log('--bg\\n  agents');\n\
                 else if (cmd === '--version') console.log('2.1.316');\n\
                 else if (cmd === 'agents') console.log(JSON.stringify([{{ id: 'ab12cd' }}]));\n",
                serde_json::to_string(&log_path.to_string_lossy().into_owned()).unwrap()
            ),
        )
        .unwrap();

        #[cfg(windows)]
        let node_names = ["node.exe"];
        #[cfg(not(windows))]
        let node_names = ["node"];
        let Some(node) = crate::store::cli_command::find_in_path(&node_names) else {
            return;
        };
        let prefix = vec![js_path.to_string_lossy().into_owned()];
        let probe = probe_claude_bg_with_args(&node.file, &prefix);
        assert!(probe.supported, "probe via node + script.js must succeed");
        assert_eq!(probe.version.as_deref(), Some("2.1.316"));

        let listed = list_claude_bg_with_args(&node.file, &prefix, &[]);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["id"], "ab12cd");

        assert!(stop_claude_bg_with_args(&node.file, &prefix, "ab12cd", &[]));
        let log = std::fs::read_to_string(&log_path).unwrap();
        assert!(log.contains("--help"));
        assert!(log.contains("--version"));
        assert!(log.contains("agents --json --all"));
        assert!(log.contains("stop ab12cd"));
    }
}
