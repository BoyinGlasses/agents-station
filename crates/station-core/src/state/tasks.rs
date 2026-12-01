use crate::atomic::{write_bytes_atomic, write_json_atomic};
use crate::redact::redact;
use crate::shared::quick_choices::{QuickChoice, quick_choices};
use crate::state::bg_sessions::{
    BgProbeResult, BgSessionWatcher, BgWatcherEvent, print_settings, probe_claude_bg_with_args,
};
use crate::state::git::CREATE_NO_WINDOW;
use crate::store::agent_rpc::{
    AgentRpcClient, ApprovalReply, RpcProtocolKind, RpcSessionEvent, build_acp_prompt_sequence,
    parse_rpc_line,
};
use crate::store::cli_command::{ResolvedCli, find_claude_bin, find_in_path};
use crate::store::shots::{ShotOpts, shoot_local_page, shots_in};
use base64::Engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

const MAX_TEXT: usize = 4000;
const MAX_CONCURRENT: usize = 3;
const MAX_PER_HOUR: usize = 12;
const MAX_COMPLETED: usize = 30;
const MAX_TASK_IMAGES: usize = 4;
const MAX_TASK_IMAGE_DATA_URL_LEN: usize = 3_500_000;
const MAX_THREADS: usize = 300;
const THREAD_TTL_MS: u64 = 6 * 3_600_000;
pub const MAX_TASK_OUTPUT_BYTES: u64 = 1024 * 1024;
pub const DEFAULT_TASK_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
pub struct TaskCommandSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub stdin_payload: Option<String>,
}

pub type CommandOverride =
    Arc<dyn Fn(&TaskStartRequest, &str) -> Option<TaskCommandSpec> + Send + Sync>;

pub type RpcPermissionHandler = Arc<
    dyn Fn(
            String,
            String,
            String,
            Value,
            Vec<(String, String)>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalReply> + Send>>
        + Send
        + Sync,
>;

pub fn resolve_agent_cli(agent: &str) -> Option<ResolvedCli> {
    let env_key = match agent {
        "claude" => Some("OFFICE_CLAUDE_BIN"),
        "codex" => Some("OFFICE_CODEX_BIN"),
        "opencode" => Some("OFFICE_OPENCODE_BIN"),
        "antigravity" => Some("OFFICE_ANTIGRAVITY_BIN"),
        "zcode" => Some("OFFICE_ZCODE_BIN"),
        _ => None,
    };
    if let Some(k) = env_key
        && let Ok(v) = std::env::var(k)
    {
        let trimmed = crate::store::cli_command::unquote_env_path(&v);
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            let mut resolved = crate::store::cli_command::resolve_cli_command(&p, 0)?;
            if agent == "antigravity" {
                resolved.protocol = Some("acp".to_owned());
            }
            return Some(resolved);
        }
    }
    if agent == "claude" {
        return find_claude_bin();
    }
    let names: &[&str] = match agent {
        "codex" => &["codex.exe", "codex.cmd", "codex"],
        "opencode" => &["opencode.exe", "opencode.cmd", "opencode"],
        "antigravity" => &["agy.exe", "agy.cmd", "agy"],
        "zcode" => &["zcode.exe", "zcode"],
        _ => return None,
    };
    let mut found = find_in_path(names)?;
    if agent == "antigravity" {
        found.protocol = Some("acp".to_owned());
    }
    Some(found)
}

pub fn available_agents() -> Vec<Value> {
    const ALL: [(&str, &str); 4] = [
        ("claude", "Claude Code"),
        ("codex", "Codex"),
        ("opencode", "OpenCode"),
        ("antigravity", "Antigravity"),
    ];
    ALL.iter()
        .filter(|(id, _)| resolve_agent_cli(id).is_some())
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect()
}

pub fn build_command_for_cli(cli: &ResolvedCli, req: &TaskStartRequest) -> Option<TaskCommandSpec> {
    let prompt: String = req.text.trim().chars().take(MAX_TEXT).collect();
    if prompt.is_empty() {
        return None;
    }
    if !req.model.is_empty() && !valid_model_id(&req.model) {
        return None;
    }
    let mut args = cli.args.clone();
    let mut stdin_payload = None;
    match req.agent.as_str() {
        "claude" => {
            args.push("--output-format".into());
            args.push("text".into());
            if !req.model.is_empty() {
                args.push("--model".into());
                args.push(req.model.clone());
            }
            if req.fork {
                args.push("--fork-session".into());
            }
            args.push("-p".into());
            args.push("--".into());
            args.push(prompt);
        }
        "codex" => {
            args.push("exec".into());
            if !req.model.is_empty() {
                args.push("-m".into());
                args.push(req.model.clone());
            }
            args.push("--".into());
            args.push(prompt);
        }
        "opencode" => {
            args.push("run".into());
            if !req.model.is_empty() {
                args.push("-m".into());
                args.push(req.model.clone());
            }
            args.push("--".into());
            args.push(prompt);
        }
        "antigravity" => {
            args.push("--acp".into());
            stdin_payload = Some(build_acp_prompt_sequence(&req.dir, &prompt));
        }
        "zcode" => {
            args.push("-p".into());
            args.push("--".into());
            args.push(prompt);
        }
        _ => return None,
    }
    Some(TaskCommandSpec {
        program: cli.file.clone(),
        args,
        stdin_payload,
    })
}

fn default_command_for(req: &TaskStartRequest) -> Option<TaskCommandSpec> {
    let cli = resolve_agent_cli(&req.agent)?;
    build_command_for_cli(&cli, req)
}

fn valid_model_id(m: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._:/#-]{0,199}$").unwrap());
    re.is_match(m)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: String,
    pub agent: String,
    pub dir: String,
    pub text: String,
    pub model: String,
    pub at: u64,
    pub sid: Option<String>,
    pub mode: String,
    pub status: String,
    pub result: String,
    pub error: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shots: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<QuickChoice>,
}

#[derive(Debug, Clone)]
pub struct TaskStartRequest {
    pub dir: String,
    pub text: String,
    pub agent: String,
    pub model: String,
    pub fork: bool,
}

#[derive(Debug, Clone, Default)]
pub struct WorkRequest {
    pub dir: String,
    pub text: String,
    pub agent: String,
    pub model: String,
    pub fork: bool,
    pub resume_sid: Option<String>,
    pub claude_config_dir: Option<PathBuf>,
    pub images: Vec<String>,
    pub use_bg: bool,
    pub data_dir: Option<PathBuf>,
    pub port: Option<u16>,
    pub thread_key: Option<String>,
    pub task_id: Option<String>,
    pub station_exe: Option<PathBuf>,
}

fn hook_send_cmd(station_exe: Option<&Path>) -> String {
    let exe = station_exe
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| PathBuf::from("agents-station"));
    let fwd = exe.to_string_lossy().replace('\\', "/");
    format!("\"{fwd}\" hook")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadEntry {
    pub sid: String,
    pub at: u64,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamStepUpdate {
    pub sid: Option<String>,
    pub step: Option<String>,
    pub result: Option<String>,
    pub error: Option<String>,
}

fn format_step_label(name: &str, input: &Value) -> String {
    let base_of = |key: &str| -> String {
        input
            .get(key)
            .and_then(Value::as_str)
            .and_then(|p| Path::new(p).file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned()
    };
    let clean = |s: &str, max: usize| -> String {
        let oneliner: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
        redact(&oneliner).chars().take(max).collect()
    };
    let normalized = match name {
        "read" => "Read",
        "edit" => "Edit",
        "write" => "Write",
        "bash" => "Bash",
        "grep" => "Grep",
        "glob" => "Glob",
        _ => name,
    };
    match normalized {
        "Read" => format!("📖 Read {}", base_of("file_path")),
        "Edit" | "MultiEdit" | "NotebookEdit" => {
            let f = if name == "NotebookEdit" {
                base_of("notebook_path")
            } else {
                base_of("file_path")
            };
            format!("✏️ Edit {f}")
        }
        "Write" => format!("📝 Write {}", base_of("file_path")),
        "Bash" => {
            let txt = input
                .get("description")
                .or_else(|| input.get("command"))
                .and_then(Value::as_str)
                .unwrap_or("");
            format!("▶ {}", clean(txt, 70))
        }
        "Grep" | "Glob" => format!(
            "🔍 {}",
            clean(input.get("pattern").and_then(Value::as_str).unwrap_or(""), 50)
        ),
        "WebSearch" => format!(
            "🌐 {}",
            clean(input.get("query").and_then(Value::as_str).unwrap_or(""), 60)
        ),
        "WebFetch" => format!(
            "🌐 {}",
            clean(input.get("url").and_then(Value::as_str).unwrap_or(""), 60)
        ),
        "Task" | "Agent" => format!(
            "🤖 {}",
            clean(input.get("description").and_then(Value::as_str).unwrap_or(""), 60)
        ),
        "TodoWrite" => "☑️ Todos".to_owned(),
        _ => format!("⚙️ {}", clean(name, 40)),
    }
}

pub fn parse_stream_json_line(line: &str) -> Option<StreamStepUpdate> {
    let j: Value = serde_json::from_str(line.trim()).ok()?;
    let typ = j.get("type").and_then(Value::as_str).unwrap_or("");
    if let Some(z_sid) = j.get("sessionId").and_then(Value::as_str) {
        return Some(StreamStepUpdate {
            sid: Some(z_sid.to_owned()),
            step: None,
            result: (typ == "result")
                .then(|| j.get("response").and_then(Value::as_str).unwrap_or("").to_owned()),
            error: None,
        });
    }
    if typ == "system"
        && j.get("subtype").and_then(Value::as_str) == Some("init")
        && let Some(sid) = j.get("session_id").and_then(Value::as_str)
    {
        return Some(StreamStepUpdate {
            sid: Some(sid.to_owned()),
            step: None,
            result: None,
            error: None,
        });
    }
    if typ == "assistant" && j.get("parent_tool_use_id").is_none_or(Value::is_null) {
        let blocks = j
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_array)?;
        for b in blocks {
            if b.get("type").and_then(Value::as_str) == Some("tool_use") {
                let name = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                let input = b.get("input").unwrap_or(&Value::Null);
                return Some(StreamStepUpdate {
                    sid: None,
                    step: Some(format_step_label(name, input)),
                    result: None,
                    error: None,
                });
            }
        }
    }
    if typ == "result" {
        let res = j
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let is_err = j.get("is_error").and_then(Value::as_bool).unwrap_or(false);
        return Some(StreamStepUpdate {
            sid: None,
            step: None,
            result: (!res.is_empty()).then_some(res.clone()),
            error: if is_err {
                Some(if !res.is_empty() {
                    res
                } else {
                    j.get("subtype")
                        .and_then(Value::as_str)
                        .unwrap_or("error")
                        .to_owned()
                })
            } else {
                None
            },
        });
    }
    None
}

pub fn save_task_images(data_dir: &Path, task_id: &str, images: &[String]) -> Vec<PathBuf> {
    static DATA_RE: OnceLock<Regex> = OnceLock::new();
    let re = DATA_RE
        .get_or_init(|| Regex::new(r"^data:image/(jpeg|png|webp);base64,([A-Za-z0-9+/=]+)$").unwrap());
    let img_dir = data_dir.join("task-images");
    let mut out = Vec::new();
    for (idx, raw) in images.iter().take(MAX_TASK_IMAGES).enumerate() {
        if raw.len() > MAX_TASK_IMAGE_DATA_URL_LEN {
            continue;
        }
        let Some(caps) = re.captures(raw) else {
            continue;
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&caps[2]) else {
            continue;
        };
        if std::fs::create_dir_all(&img_dir).is_err() {
            break;
        }
        let ext = if &caps[1] == "jpeg" { "jpg" } else { &caps[1] };
        let path = img_dir.join(format!("{task_id}-{}.{ext}", idx + 1));
        if write_bytes_atomic(&path, &bytes).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            out.push(path);
        }
    }
    out
}

pub(crate) fn is_valid_resume_sid(sid: &str) -> bool {
    if sid.is_empty()
        || sid.starts_with('-')
        || sid.len() > 120
        || !sid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
    {
        return false;
    }
    if let Some((prefix, rest)) = sid.split_once(':') {
        !prefix.is_empty() && !rest.is_empty() && !rest.starts_with('-')
    } else {
        true
    }
}

fn prompt_with_saved_images(base_prompt: &str, saved_images: &[PathBuf]) -> String {
    if saved_images.is_empty() {
        return base_prompt.to_owned();
    }
    let noun = if saved_images.len() > 1 {
        "Attached images (read them)"
    } else {
        "Attached image (read it)"
    };
    let list = saved_images
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    format!("{base_prompt}\n\n{noun}:\n{list}")
}

pub fn build_work_command(
    cli: &ResolvedCli,
    req: &WorkRequest,
    saved_images: &[PathBuf],
) -> Option<TaskCommandSpec> {
    let base_prompt: String = req.text.trim().chars().take(MAX_TEXT).collect();
    if base_prompt.is_empty() {
        return None;
    }
    let prompt = if req.agent != "zcode" {
        prompt_with_saved_images(&base_prompt, saved_images)
    } else {
        base_prompt
    };
    if let Some(sid) = req.resume_sid.as_deref().filter(|s| !s.is_empty())
        && !is_valid_resume_sid(sid)
    {
        return None;
    }
    if !req.model.is_empty() && req.model.starts_with('-') {
        return None;
    }
    let agent = if req.agent.is_empty() {
        "claude"
    } else {
        req.agent.as_str()
    };
    let mut args = cli.args.clone();
    let mut stdin_payload = None;
    match agent {
        "claude" => {
            if req.use_bg {
                args.push("--bg".into());
                if !req.model.is_empty() {
                    args.push("--model".into());
                    args.push(req.model.clone());
                }
                if let Some(sid) = req.resume_sid.as_deref().filter(|s| !s.is_empty()) {
                    args.push("--resume".into());
                    args.push(sid.to_owned());
                }
                if let Some(port) = req.port {
                    let send_cmd = hook_send_cmd(req.station_exe.as_deref());
                    args.push("--settings".into());
                    args.push(crate::state::bg_sessions::bg_settings(port, &send_cmd));
                }
                args.push("--".into());
                args.push(prompt);
            } else {
                args.push("--output-format".into());
                args.push("stream-json".into());
                args.push("--verbose".into());
                if !req.model.is_empty() {
                    args.push("--model".into());
                    args.push(req.model.clone());
                }
                if let Some(sid) = req.resume_sid.as_deref().filter(|s| !s.is_empty()) {
                    args.push("--resume".into());
                    args.push(sid.to_owned());
                    if req.fork {
                        args.push("--fork-session".into());
                    }
                }
                if let Some(port) = req.port {
                    let send_cmd = hook_send_cmd(req.station_exe.as_deref());
                    let tid = req.task_id.as_deref().unwrap_or("live");
                    args.push("--settings".into());
                    args.push(print_settings(port, tid, &send_cmd));
                }
                args.push("-p".into());
                args.push("--".into());
                args.push(prompt);
            }
        }
        "codex" | "opencode" | "antigravity" | "zcode" => {
            if agent == "zcode" {
                args.push("--output-format".into());
                args.push("stream-json".into());
                args.push("--mode".into());
                args.push("build".into());
                if let Some(sid) = req.resume_sid.as_deref().filter(|s| !s.is_empty()) {
                    args.push("--resume".into());
                    args.push(sid.to_owned());
                }
                for img in saved_images {
                    args.push("--attach".into());
                    args.push(img.display().to_string());
                }
                args.push("-p".into());
                args.push("--".into());
                args.push(prompt);
            } else {
                let simple = build_command_for_cli(
                    cli,
                    &TaskStartRequest {
                        dir: req.dir.clone(),
                        text: prompt,
                        agent: agent.to_owned(),
                        model: req.model.clone(),
                        fork: req.fork,
                    },
                )?;
                args = simple.args;
                stdin_payload = simple.stdin_payload;
            }
        }
        _ => return None,
    }
    Some(TaskCommandSpec {
        program: cli.file.clone(),
        args,
        stdin_payload,
    })
}

pub fn load_threads(data_dir: &Path, now_ms: u64) -> HashMap<String, ThreadEntry> {
    let path = data_dir.join("task-threads.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let entries: Vec<(String, ThreadEntry)> = serde_json::from_str(&raw).unwrap_or_default();
    entries
        .into_iter()
        .filter(|(_, t)| !t.sid.is_empty() && !t.running && now_ms.saturating_sub(t.at) < THREAD_TTL_MS)
        .take(MAX_THREADS)
        .collect()
}

pub fn save_threads(
    data_dir: &Path,
    threads: &HashMap<String, ThreadEntry>,
    now_ms: u64,
) -> anyhow::Result<()> {
    let mut list: Vec<(&String, &ThreadEntry)> = threads
        .iter()
        .filter(|(_, t)| !t.sid.is_empty() && !t.running && now_ms.saturating_sub(t.at) < THREAD_TTL_MS)
        .collect();
    list.sort_by(|a, b| a.1.at.cmp(&b.1.at));
    if list.len() > MAX_THREADS {
        let drop_n = list.len() - MAX_THREADS;
        list.drain(..drop_n);
    }
    write_json_atomic(&data_dir.join("task-threads.json"), &list)
}

// Atomic replacement still needs to serialize the read-modify-write sequence.
static THREADS_WRITE_LOCK: Mutex<()> = Mutex::new(());

fn persist_finished_thread(
    data_dir_opt: &Option<PathBuf>,
    thread_key: &Option<String>,
    finished: &Option<TaskRecord>,
) {
    if let (Some(dd), Some(key), Some(rec)) = (data_dir_opt, thread_key, finished)
        && let Some(sid) = &rec.sid
    {
        let _lock = THREADS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let now_ms = crate::state::sessions::now_ms();
        let mut map = load_threads(dd, now_ms);
        map.insert(
            key.clone(),
            ThreadEntry {
                sid: sid.clone(),
                at: now_ms,
                running: false,
            },
        );
        let _ = save_threads(dd, &map, now_ms);
    }
}

pub type OnTaskDone = Arc<dyn Fn(TaskRecord) + Send + Sync>;

pub struct TaskManager {
    running: HashMap<String, TaskRecord>,
    completed: VecDeque<TaskRecord>,
    kill_handles: HashMap<String, oneshot::Sender<()>>,
    recent: VecDeque<u64>,
    binds: HashMap<String, (String, String)>,
    bg_probe: BgProbeResult,
    bg_watcher: BgSessionWatcher,
    bg_callbacks: HashMap<String, (Option<PathBuf>, Option<String>, u64)>,
    done_callbacks: HashMap<String, OnTaskDone>,
    command_override: Option<CommandOverride>,
    timeout: Duration,
    seq: u64,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskManager {
    pub fn new() -> Self {
        Self {
            running: HashMap::new(),
            completed: VecDeque::new(),
            kill_handles: HashMap::new(),
            recent: VecDeque::new(),
            binds: HashMap::new(),
            bg_probe: BgProbeResult::default(),
            bg_watcher: BgSessionWatcher::default(),
            bg_callbacks: HashMap::new(),
            done_callbacks: HashMap::new(),
            command_override: None,
            timeout: DEFAULT_TASK_TIMEOUT,
            seq: 0,
        }
    }

    pub fn track_bg_job(&mut self, task_id: String, job_id: String, started_at: u64) {
        self.bg_watcher.track(task_id, job_id, started_at);
    }

    pub fn mark_backgrounded(
        &mut self,
        task_id: &str,
        job_id: String,
        started_at: u64,
        on_done: Option<OnTaskDone>,
        data_dir: Option<PathBuf>,
        thread_key: Option<String>,
    ) -> bool {
        let Some(rec) = self.running.get_mut(task_id) else {
            return false;
        };
        self.kill_handles.remove(task_id);
        rec.mode = "bg".to_owned();
        self.bg_watcher.track(task_id.to_owned(), job_id, started_at);
        if let Some(cb) = on_done {
            self.done_callbacks
                .entry(task_id.to_owned())
                .or_insert(cb);
        }
        self.bg_callbacks
            .insert(task_id.to_owned(), (data_dir, thread_key, started_at));
        true
    }

    pub fn take_done_callback(&mut self, id: &str) -> Option<OnTaskDone> {
        self.done_callbacks.remove(id)
    }

    pub fn has_tracked_bg_jobs(&self) -> bool {
        !self.bg_watcher.is_empty()
    }

    pub fn poll_bg_rows(&mut self, rows: &[Value], now_ms: u64) -> Vec<BgWatcherEvent> {
        self.poll_bg_rows_with_completions(rows, now_ms).0
    }

    pub fn poll_bg_rows_with_completions(
        &mut self,
        rows: &[Value],
        now_ms: u64,
    ) -> (Vec<BgWatcherEvent>, Vec<(TaskRecord, OnTaskDone)>) {
        let evs = self.bg_watcher.poll_rows(rows, now_ms);
        let mut completions = Vec::new();
        for ev in &evs {
            match ev {
                BgWatcherEvent::SidBound { task_id, sid } => {
                    if let Some(rec) = self.running.get_mut(task_id) {
                        rec.sid = Some(sid.clone());
                    }
                }
                BgWatcherEvent::Ended { task_id, status, error } => {
                    let err = error.as_deref().unwrap_or("");
                    let finished = self.complete_with_status(task_id, status, "", err);
                    let cb = self.done_callbacks.remove(task_id);
                    if let Some((dd, tk, _)) = self.bg_callbacks.remove(task_id) {
                        persist_finished_thread(&dd, &tk, &finished);
                    }
                    if let (Some(rec), Some(cb)) = (finished, cb) {
                        completions.push((rec, cb));
                    }
                }
                BgWatcherEvent::Phase { .. } => {}
            }
        }
        (evs, completions)
    }

    pub fn set_command_override(&mut self, f: CommandOverride) {
        self.command_override = Some(f);
    }

    pub fn has_command_override(&self) -> bool {
        self.command_override.is_some()
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    pub fn set_bg_probe(&mut self, probe: BgProbeResult) {
        self.bg_probe = probe;
    }

    pub fn bg_probe(&self) -> &BgProbeResult {
        &self.bg_probe
    }

    pub fn probe_bg(&mut self) -> BgProbeResult {
        if let Some(cli) = resolve_agent_cli("claude") {
            self.bg_probe = probe_claude_bg_with_args(&cli.file, &cli.args);
        } else {
            self.bg_probe = BgProbeResult::default();
        }
        self.bg_probe.clone()
    }

    fn resolve_spec(&self, req: &TaskStartRequest, task_id: &str) -> Option<TaskCommandSpec> {
        if let Some(f) = &self.command_override {
            return f(req, task_id);
        }
        default_command_for(req)
    }

    pub fn validate_and_register(&mut self, req: TaskStartRequest, now_ms: u64) -> Value {
        let text: String = req.text.trim().chars().take(MAX_TEXT).collect();
        if text.is_empty() {
            return json!({ "ok": false, "code": "empty" });
        }
        if self.running.len() >= MAX_CONCURRENT {
            return json!({ "ok": false, "code": "busy" });
        }
        while let Some(&oldest) = self.recent.front() {
            if now_ms.saturating_sub(oldest) > 3_600_000 {
                self.recent.pop_front();
            } else {
                break;
            }
        }
        if self.recent.len() >= MAX_PER_HOUR {
            return json!({ "ok": false, "code": "tooMany" });
        }
        let agent = if req.agent.is_empty() {
            "claude"
        } else {
            req.agent.as_str()
        };
        if !matches!(agent, "claude" | "codex" | "opencode" | "antigravity" | "zcode") {
            return json!({ "ok": false, "code": "noAgent" });
        }
        if matches!(agent, "antigravity" | "zcode") && req.fork {
            return json!({ "ok": false, "code": "noAgent" });
        }
        if !req.model.is_empty() && (!valid_model_id(&req.model) || agent == "zcode") {
            return json!({ "ok": false, "code": "badModel" });
        }
        if req.dir.is_empty()
            || crate::state::models::is_unc_or_network_path(&req.dir)
            || !Path::new(&req.dir).is_dir()
        {
            return json!({ "ok": false, "code": "noDir" });
        }

        self.seq += 1;
        let id = format!("{now_ms:x}_{}", self.seq);
        let rec = TaskRecord {
            id: id.clone(),
            agent: agent.to_owned(),
            dir: req.dir,
            text: redact(&text).chars().take(200).collect(),
            model: req.model,
            at: now_ms,
            sid: None,
            mode: "print".to_owned(),
            status: "running".to_owned(),
            result: String::new(),
            error: String::new(),
            shots: Vec::new(),
            choices: Vec::new(),
        };
        self.running.insert(id, rec.clone());
        self.recent.push_back(now_ms);
        json!({ "ok": true, "task": rec })
    }

    fn rollback_registration(&mut self, id: &str, at: u64) {
        self.running.remove(id);
        if let Some(index) = self.recent.iter().position(|&entry| entry == at) {
            self.recent.remove(index);
        }
        self.done_callbacks.remove(id);
    }

    pub fn bind(&mut self, job_id: &str, sid: &str, inbox: &str) {
        if !job_id.is_empty() {
            self.binds
                .insert(job_id.to_owned(), (sid.to_owned(), inbox.to_owned()));
            if let Some(t) = self.running.get_mut(job_id) {
                t.sid = Some(sid.to_owned());
            }
        }
    }

    pub fn finish(&mut self, id: &str) -> Option<TaskRecord> {
        if let Some(tx) = self.kill_handles.remove(id) {
            let _ = tx.send(());
        }
        self.binds.remove(id);
        let rec = self.running.remove(id)?;
        self.push_completed(rec.clone());
        Some(rec)
    }

    pub fn stop(&mut self, id: &str) -> bool {
        self.stop_inner(id, false).0
    }

    pub fn stop_with_meta(
        &mut self,
        id: &str,
    ) -> (bool, Option<String>, Option<TaskRecord>, Option<OnTaskDone>) {
        self.stop_inner(id, true)
    }

    fn stop_inner(
        &mut self,
        id: &str,
        take_done_cb: bool,
    ) -> (bool, Option<String>, Option<TaskRecord>, Option<OnTaskDone>) {
        let had_kill = self
            .kill_handles
            .remove(id)
            .map(|tx| {
                let _ = tx.send(());
            })
            .is_some();
        let bg_job_id = self.bg_watcher.untrack(id);
        self.bg_callbacks.remove(id);
        let done_cb = if take_done_cb || (!had_kill && bg_job_id.is_some()) {
            self.done_callbacks.remove(id)
        } else {
            None
        };
        self.binds.remove(id);
        let mut stopped_rec = if let Some(mut rec) = self.running.remove(id) {
            rec.status = "stopped".to_owned();
            self.push_completed(rec.clone());
            Some(rec)
        } else {
            None
        };
        let was_stopped = stopped_rec.is_some();
        if stopped_rec.is_none() {
            stopped_rec = self
                .completed
                .iter()
                .rev()
                .find(|r| r.id == id && r.status == "stopped")
                .cloned();
        }
        (was_stopped, bg_job_id, stopped_rec, done_cb)
    }

    pub fn take_recently_stopped(&mut self, id: &str) -> Option<TaskRecord> {
        if let Some(mut rec) = self.running.remove(id) {
            rec.status = "stopped".to_owned();
            self.push_completed(rec.clone());
            return Some(rec);
        }
        self.completed
            .iter()
            .rev()
            .find(|r| r.id == id && r.status == "stopped")
            .cloned()
    }

    fn push_completed(&mut self, rec: TaskRecord) {
        self.completed.push_back(rec);
        while self.completed.len() > MAX_COMPLETED {
            self.completed.pop_front();
        }
    }

    pub fn complete(&mut self, id: &str, ok: bool, stdout: &str, stderr: &str) -> Option<TaskRecord> {
        self.complete_with_status(id, if ok { "done" } else { "failed" }, stdout, stderr)
    }

    pub fn complete_with_status(
        &mut self,
        id: &str,
        status: &str,
        stdout: &str,
        stderr: &str,
    ) -> Option<TaskRecord> {
        self.kill_handles.remove(id);
        self.binds.remove(id);
        let mut rec = self.running.remove(id)?;
        let extracted = shots_in(stdout);
        rec.shots = extracted.urls;
        rec.choices = quick_choices(&extracted.text);
        if let Some(rpc_val) = extracted.text.lines().rev().find_map(parse_rpc_line)
            && let Some(r) = rpc_val.get("result").and_then(Value::as_str)
        {
            rec.result = redact(r).chars().take(2000).collect();
        } else {
            rec.result = redact(&extracted.text).chars().take(2000).collect();
        }
        rec.error = redact(stderr.trim()).chars().take(400).collect();
        rec.status = status.to_owned();
        self.push_completed(rec.clone());
        Some(rec)
    }

    pub fn get(&self, id: &str) -> Option<TaskRecord> {
        self.running.get(id).cloned()
    }

    pub fn of_sid(&self, sid: &str) -> Option<TaskRecord> {
        self.running
            .values()
            .find(|t| t.sid.as_deref() == Some(sid))
            .cloned()
    }

    pub fn inbox_of(&self, id: &str) -> Option<String> {
        self.binds
            .get(id)
            .map(|(_, ib)| ib.clone())
            .filter(|s| !s.is_empty())
    }

    pub fn list(&self) -> Vec<&TaskRecord> {
        self.running.values().collect()
    }

    pub fn recent_completed(&self) -> Vec<&TaskRecord> {
        self.completed.iter().collect()
    }

    pub fn dispatch_work(
        tasks: Arc<Mutex<TaskManager>>,
        req: WorkRequest,
        now_ms: u64,
        on_step: Option<Arc<dyn Fn(String, String) + Send + Sync>>,
        on_done: Option<Arc<dyn Fn(TaskRecord) + Send + Sync>>,
    ) -> Value {
        Self::dispatch_work_with_permissions(tasks, req, now_ms, on_step, on_done, None)
    }

    pub fn dispatch_work_with_permissions(
        tasks: Arc<Mutex<TaskManager>>,
        mut req: WorkRequest,
        now_ms: u64,
        on_step: Option<Arc<dyn Fn(String, String) + Send + Sync>>,
        on_done: Option<Arc<dyn Fn(TaskRecord) + Send + Sync>>,
        on_permission: Option<RpcPermissionHandler>,
    ) -> Value {
        req.text = req.text.trim().chars().take(MAX_TEXT).collect();
        if req.agent.is_empty() {
            req.agent = "claude".to_owned();
        }
        let simple = TaskStartRequest {
            dir: req.dir.clone(),
            text: req.text.clone(),
            agent: req.agent.clone(),
            model: req.model.clone(),
            fork: req.fork,
        };
        let (has_override, interactive_proto) = {
            let guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
            let has_ov = guard.command_override.is_some();
            let proto = if !has_ov && on_permission.is_some() {
                match req.agent.as_str() {
                    "antigravity" => Some((RpcProtocolKind::Acp, "--acp")),
                    "opencode" => Some((RpcProtocolKind::Acp, "acp")),
                    "codex" => Some((RpcProtocolKind::CodexAppServer, "app-server")),
                    _ => None,
                }
            } else {
                None
            };
            (has_ov, proto)
        };
        if let Some((proto_kind, rpc_subcmd)) = interactive_proto {
            let (res, task_id, cli, dir, timeout, model, resume_sid, data_dir_opt, thread_key) = {
                let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
                let reg = guard.validate_and_register(simple.clone(), now_ms);
                if reg.get("ok").and_then(Value::as_bool) != Some(true) {
                    return reg;
                }
                let id = reg["task"]["id"].as_str().unwrap_or("").to_owned();
                if let Some(s) = req.resume_sid.as_deref().filter(|s| !s.is_empty())
                    && !is_valid_resume_sid(s)
                {
                    guard.rollback_registration(&id, now_ms);
                    return json!({ "ok": false, "code": "badSid" });
                }
                let Some(cli) = resolve_agent_cli(&req.agent) else {
                    guard.rollback_registration(&id, now_ms);
                    return json!({ "ok": false, "code": "noAgent" });
                };
                if let Some(cb) = on_done {
                    guard.done_callbacks.insert(id.clone(), cb);
                }
                let valid_resume = req
                    .resume_sid
                    .clone()
                    .filter(|s| !s.is_empty() && is_valid_resume_sid(s));
                (
                    reg,
                    id,
                    cli,
                    req.dir.clone(),
                    guard.timeout,
                    req.model.clone(),
                    valid_resume,
                    req.data_dir.clone(),
                    req.thread_key.clone(),
                )
            };
            let saved_imgs = data_dir_opt
                .as_deref()
                .map(|dd| save_task_images(dd, &task_id, &req.images))
                .unwrap_or_default();
            let prompt = prompt_with_saved_images(&req.text, &saved_imgs);
            let (events_tx, mut events_rx) = tokio::sync::mpsc::channel::<RpcSessionEvent>(64);
            let mut rpc_args = cli.args.clone();
            rpc_args.push(rpc_subcmd.into());
            let rpc = match AgentRpcClient::spawn(
                proto_kind,
                &cli.file,
                &rpc_args,
                Path::new(&dir),
                &[],
                events_tx,
            ) {
                Ok(c) => c,
                Err(e) => {
                    let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
                    guard.rollback_registration(&task_id, now_ms);
                    return json!({
                        "ok": false,
                        "code": "noAgent",
                        "error": e.to_string(),
                    });
                }
            };
            let (kill_tx, kill_rx) = oneshot::channel::<()>();
            let stopped_during_spawn = {
                let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
                if !guard.running.contains_key(&task_id) {
                    Some((
                        guard.take_recently_stopped(&task_id),
                        guard.take_done_callback(&task_id),
                    ))
                } else {
                    guard.kill_handles.insert(task_id.clone(), kill_tx);
                    None
                }
            };
            if let Some((stopped_rec, stopped_cb)) = stopped_during_spawn {
                drop(rpc);
                if let (Some(rec), Some(cb)) = (stopped_rec, stopped_cb) {
                    tokio::spawn(async move {
                        cb(rec);
                    });
                }
                return res;
            }
            let tasks_bg = Arc::clone(&tasks);
            let id_bg = task_id.clone();
            let tasks_sid = Arc::clone(&tasks);
            let id_sid = task_id.clone();
            let agent_sid = req.agent.clone();
            let id_step = task_id.clone();
            let step_cb = on_step.clone();
            let perm_cb = on_permission.expect("checked is_some");
            tokio::spawn(async move {
                let id_perm = id_bg.clone();
                let opts = InteractiveTurnOpts {
                    kind: proto_kind,
                    cwd: dir,
                    prompt,
                    model,
                    resume_sid,
                    timeout,
                };
                let outcome = tokio::select! {
                    r = run_interactive_rpc_turn(
                        &rpc,
                        opts,
                        &mut events_rx,
                        move |_req_id, method, tool, input, options| {
                            perm_cb(id_perm.clone(), method, tool, input, options)
                        },
                        move |sid| {
                            if let Some(rec) = tasks_sid
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .running
                                .get_mut(&id_sid)
                            {
                                rec.sid = Some(normalize_task_sid(&agent_sid, &sid));
                            }
                        },
                        move |step| {
                            if let Some(cb) = &step_cb {
                                cb(id_step.clone(), step);
                            }
                        },
                    ) => Some(r),
                    _ = kill_rx => None,
                };
                drop(rpc);
                let (finished, done_cb) = match outcome {
                    Some(Ok(out_s)) => {
                        let (rec, cb) = {
                            let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                            let rec = guard
                                .complete(&id_bg, true, &out_s, "")
                                .or_else(|| guard.take_recently_stopped(&id_bg));
                            let cb = guard.take_done_callback(&id_bg);
                            (rec, cb)
                        };
                        persist_finished_thread(&data_dir_opt, &thread_key, &rec);
                        (rec, cb)
                    }
                    Some(Err(err)) => {
                        let err_s = err.to_string();
                        let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let rec = guard
                            .complete(&id_bg, false, "", &err_s)
                            .or_else(|| guard.take_recently_stopped(&id_bg));
                        let cb = guard.take_done_callback(&id_bg);
                        (rec, cb)
                    }
                    None => {
                        let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let rec = guard.take_recently_stopped(&id_bg);
                        let cb = guard.take_done_callback(&id_bg);
                        (rec, cb)
                    }
                };
                if let (Some(rec), Some(cb)) = (finished, done_cb) {
                    cb(rec);
                }
            });
            return res;
        }
        let _ = has_override;
        let (res, task_id, cmd_override, dir, timeout, cfg_dir, data_dir_opt, thread_key) = {
            let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
            let reg = guard.validate_and_register(simple.clone(), now_ms);
            if reg.get("ok").and_then(Value::as_bool) != Some(true) {
                return reg;
            }
            let id = reg["task"]["id"].as_str().unwrap_or("").to_owned();
            if let Some(s) = req.resume_sid.as_deref().filter(|s| !s.is_empty())
                && !is_valid_resume_sid(s)
            {
                guard.rollback_registration(&id, now_ms);
                return json!({ "ok": false, "code": "badSid" });
            }
            if let Some(cb) = on_done {
                guard.done_callbacks.insert(id.clone(), cb);
            }
            (
                reg,
                id,
                guard.command_override.clone(),
                req.dir.clone(),
                guard.timeout,
                req.claude_config_dir.clone(),
                req.data_dir.clone(),
                req.thread_key.clone(),
            )
        };
        req.task_id = Some(task_id.clone());
        if req.station_exe.is_none() {
            req.station_exe = std::env::current_exe().ok();
        }
        let saved_imgs = data_dir_opt
            .as_deref()
            .map(|dd| save_task_images(dd, &task_id, &req.images))
            .unwrap_or_default();
        let spec = if let Some(f) = cmd_override {
            f(&simple, &task_id)
        } else {
            resolve_agent_cli(&req.agent).and_then(|cli| build_work_command(&cli, &req, &saved_imgs))
        };
        let Some(spec) = spec else {
            let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
            guard.rollback_registration(&task_id, now_ms);
            return json!({ "ok": false, "code": "noAgent" });
        };

        let has_stdin = spec.stdin_payload.is_some();
        let mut cmd = tokio::process::Command::new(&spec.program);
        cmd.args(&spec.args)
            .current_dir(&dir)
            .stdin(if has_stdin { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(cfg) = &cfg_dir {
            cmd.env("CLAUDE_CONFIG_DIR", cfg);
        }
        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
                guard.rollback_registration(&task_id, now_ms);
                return json!({
                    "ok": false,
                    "code": "noAgent",
                    "error": e.to_string(),
                });
            }
        };

        let (kill_tx, kill_rx) = oneshot::channel::<()>();
        let stopped_during_spawn = {
            let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.running.contains_key(&task_id) {
                Some((
                    guard.take_recently_stopped(&task_id),
                    guard.take_done_callback(&task_id),
                ))
            } else {
                guard.kill_handles.insert(task_id.clone(), kill_tx);
                None
            }
        };
        if let Some((stopped_rec, stopped_cb)) = stopped_during_spawn {
            let _ = child.start_kill();
            drop(child);
            if let (Some(rec), Some(cb)) = (stopped_rec, stopped_cb) {
                tokio::spawn(async move {
                    cb(rec);
                });
            }
            return res;
        }

        let tasks_bg = Arc::clone(&tasks);
        let id_bg = task_id.clone();
        let stdin_data = spec.stdin_payload;
        tokio::spawn(async move {
            let mut child = child;
            let stdin_pipe = child.stdin.take();
            let stdout_pipe = child.stdout.take();
            let stderr_pipe = child.stderr.take();

            let write_stdin = async move {
                if let (Some(payload), Some(mut stdin)) = (stdin_data, stdin_pipe) {
                    let _ = stdin.write_all(payload.as_bytes()).await;
                    let _ = stdin.shutdown().await;
                }
            };
            let tasks_step = Arc::clone(&tasks_bg);
            let id_step = id_bg.clone();
            let drain_out = async move {
                let mut raw = String::new();
                let mut stream_result: Option<String> = None;
                let mut stream_error: Option<String> = None;
                if let Some(out) = stdout_pipe {
                    let mut reader = BufReader::new(out.take(MAX_TASK_OUTPUT_BYTES));
                    let mut line = String::new();
                    while let Ok(n) = reader.read_line(&mut line).await {
                        if n == 0 {
                            break;
                        }
                        if let Some(upd) = parse_stream_json_line(&line) {
                            if let Some(sid) = upd.sid
                                && let Some(rec) = tasks_step
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .running
                                    .get_mut(&id_step)
                            {
                                rec.sid = Some(sid);
                            }
                            if let (Some(step), Some(cb)) = (upd.step, &on_step) {
                                cb(id_step.clone(), step);
                            }
                            if let Some(res_txt) = upd.result {
                                stream_result = Some(res_txt);
                            }
                            if let Some(err_txt) = upd.error {
                                stream_error = Some(err_txt);
                            }
                        }
                        raw.push_str(&line);
                        line.clear();
                    }
                }
                (raw, stream_result, stream_error)
            };
            let drain_err = async move {
                let mut buf = Vec::new();
                if let Some(err) = stderr_pipe {
                    let _ = err.take(MAX_TASK_OUTPUT_BYTES).read_to_end(&mut buf).await;
                }
                buf
            };

            enum SubOutcome {
                Finished(
                    std::io::Result<std::process::ExitStatus>,
                    (String, Option<String>, Option<String>),
                    Vec<u8>,
                ),
                TimedOut,
                Killed,
            }
            let outcome = tokio::select! {
                res = tokio::time::timeout(timeout, async {
                    let (status, (), out_res, err_buf) =
                        tokio::join!(child.wait(), write_stdin, drain_out, drain_err);
                    (status, out_res, err_buf)
                }) => match res {
                    Ok((status, out_res, err_buf)) => SubOutcome::Finished(status, out_res, err_buf),
                    Err(_) => SubOutcome::TimedOut,
                },
                _ = kill_rx => SubOutcome::Killed,
            };

            match outcome {
                SubOutcome::Finished(status, (out_raw, stream_result, stream_err), err_buf) => {
                    let ok = status.map(|s| s.success()).unwrap_or(false) && stream_err.is_none();
                    let err_s = stream_err.unwrap_or_else(|| String::from_utf8_lossy(&err_buf).into_owned());
                    let out_s = stream_result.unwrap_or(out_raw);
                    if ok
                        && req.use_bg
                        && let Some(bg_info) = crate::state::bg_sessions::parse_backgrounded(&out_s)
                    {
                        let jid = bg_info.id;
                        let marked = tasks_bg
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .mark_backgrounded(
                                &id_bg,
                                jid.clone(),
                                now_ms,
                                None,
                                data_dir_opt,
                                thread_key,
                            );
                        if !marked {
                            tokio::task::spawn_blocking(move || {
                                if let Some(cli) = resolve_agent_cli("claude") {
                                    crate::state::bg_sessions::stop_claude_bg_with_args(
                                        &cli.file,
                                        &cli.args,
                                        &jid,
                                        &[],
                                    );
                                }
                            });
                            let (stopped_rec, stopped_cb) = {
                                let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                                (
                                    guard.take_recently_stopped(&id_bg),
                                    guard.take_done_callback(&id_bg),
                                )
                            };
                            if let (Some(rec), Some(cb)) = (stopped_rec, stopped_cb) {
                                cb(rec);
                            }
                        }
                        return;
                    }
                    let (finished, done_cb) = {
                        let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let rec = guard
                            .complete(&id_bg, ok, &out_s, &err_s)
                            .or_else(|| guard.take_recently_stopped(&id_bg));
                        let cb = guard.take_done_callback(&id_bg);
                        (rec, cb)
                    };
                    persist_finished_thread(&data_dir_opt, &thread_key, &finished);
                    if let (Some(rec), Some(cb)) = (finished, done_cb) {
                        cb(rec);
                    }
                }
                SubOutcome::TimedOut => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let (finished, done_cb) = {
                        let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let rec = guard
                            .complete_with_status(&id_bg, "failed", "", "Task timed out")
                            .or_else(|| guard.take_recently_stopped(&id_bg));
                        let cb = guard.take_done_callback(&id_bg);
                        (rec, cb)
                    };
                    if let (Some(rec), Some(cb)) = (finished, done_cb) {
                        cb(rec);
                    }
                }
                SubOutcome::Killed => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let (finished, done_cb) = {
                        let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let rec = guard.take_recently_stopped(&id_bg);
                        let cb = guard.take_done_callback(&id_bg);
                        (rec, cb)
                    };
                    if let (Some(rec), Some(cb)) = (finished, done_cb) {
                        cb(rec);
                    }
                }
            }
        });
        res
    }
}

/// Validates, registers, and spawns a child CLI task with `CREATE_NO_WINDOW`.
/// Drains stdout/stderr concurrently with bounded RAM caps and an execution timeout
/// so pipes never deadlock and `TaskManager` never wedges at `MAX_CONCURRENT` (3).
pub fn start_and_spawn(
    tasks: Arc<Mutex<TaskManager>>,
    mut req: TaskStartRequest,
    now_ms: u64,
    on_done: Option<Arc<dyn Fn(TaskRecord) + Send + Sync>>,
) -> Value {
    req.text = req.text.trim().chars().take(MAX_TEXT).collect();
    let (res, task_id, spec, dir, timeout) = {
        let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
        let reg = guard.validate_and_register(req.clone(), now_ms);
        if reg.get("ok").and_then(Value::as_bool) != Some(true) {
            return reg;
        }
        let id = reg["task"]["id"].as_str().unwrap_or("").to_owned();
        if let Some(cb) = on_done {
            guard.done_callbacks.insert(id.clone(), cb);
        }
        let spec = guard.resolve_spec(&req, &id);
        let Some(spec) = spec else {
            // Release slot immediately so manager never wedges!
            guard.rollback_registration(&id, now_ms);
            return json!({ "ok": false, "code": "noAgent" });
        };
        (reg, id, spec, req.dir.clone(), guard.timeout)
    };

    let has_stdin = spec.stdin_payload.is_some();
    let mut cmd = tokio::process::Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&dir)
        .stdin(if has_stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
            guard.rollback_registration(&task_id, now_ms);
            return json!({
                "ok": false,
                "code": "noAgent",
                "error": e.to_string(),
            });
        }
    };

    let (kill_tx, kill_rx) = oneshot::channel::<()>();
    let stopped_during_spawn = {
        let mut guard = tasks.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.running.contains_key(&task_id) {
            Some((
                guard.take_recently_stopped(&task_id),
                guard.take_done_callback(&task_id),
            ))
        } else {
            guard.kill_handles.insert(task_id.clone(), kill_tx);
            None
        }
    };
    if let Some((stopped_rec, stopped_cb)) = stopped_during_spawn {
        let _ = child.start_kill();
        drop(child);
        if let (Some(rec), Some(cb)) = (stopped_rec, stopped_cb) {
            tokio::spawn(async move {
                cb(rec);
            });
        }
        return res;
    }

    let tasks_bg = Arc::clone(&tasks);
    let id_bg = task_id.clone();
    let stdin_data = spec.stdin_payload;
    tokio::spawn(async move {
        let mut child = child;
        let stdin_pipe = child.stdin.take();
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let write_stdin = async move {
            if let (Some(payload), Some(mut stdin)) = (stdin_data, stdin_pipe) {
                let _ = stdin.write_all(payload.as_bytes()).await;
                let _ = stdin.shutdown().await;
            }
        };
        let drain_out = async move {
            let mut buf = Vec::new();
            if let Some(out) = stdout_pipe {
                let _ = out.take(MAX_TASK_OUTPUT_BYTES).read_to_end(&mut buf).await;
            }
            buf
        };
        let drain_err = async move {
            let mut buf = Vec::new();
            if let Some(err) = stderr_pipe {
                let _ = err.take(MAX_TASK_OUTPUT_BYTES).read_to_end(&mut buf).await;
            }
            buf
        };

        enum Outcome {
            Finished(std::io::Result<std::process::ExitStatus>, Vec<u8>, Vec<u8>),
            TimedOut,
            Killed,
        }

        let outcome = {
            let run_fut = async {
                let (status, (), out_buf, err_buf) =
                    tokio::join!(child.wait(), write_stdin, drain_out, drain_err);
                (status, out_buf, err_buf)
            };
            tokio::select! {
                res = tokio::time::timeout(timeout, run_fut) => match res {
                    Ok((status, out_buf, err_buf)) => Outcome::Finished(status, out_buf, err_buf),
                    Err(_) => Outcome::TimedOut,
                },
                _ = kill_rx => Outcome::Killed,
            }
        };

        match outcome {
            Outcome::Finished(status, out_buf, err_buf) => {
                let ok = status.map(|s| s.success()).unwrap_or(false);
                let out_s = String::from_utf8_lossy(&out_buf);
                let err_s = String::from_utf8_lossy(&err_buf);
                let (finished, done_cb) = {
                    let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                    let rec = guard
                        .complete(&id_bg, ok, &out_s, &err_s)
                        .or_else(|| guard.take_recently_stopped(&id_bg));
                    let cb = guard.take_done_callback(&id_bg);
                    (rec, cb)
                };
                if let (Some(rec), Some(cb)) = (finished, done_cb) {
                    cb(rec);
                }
            }
            Outcome::TimedOut => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                let (finished, done_cb) = {
                    let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                    let rec = guard
                        .complete_with_status(&id_bg, "timeout", "", "task timed out")
                        .or_else(|| guard.take_recently_stopped(&id_bg));
                    let cb = guard.take_done_callback(&id_bg);
                    (rec, cb)
                };
                if let (Some(rec), Some(cb)) = (finished, done_cb) {
                    cb(rec);
                }
            }
            Outcome::Killed => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                let (finished, done_cb) = {
                    let mut guard = tasks_bg.lock().unwrap_or_else(|e| e.into_inner());
                    let rec = guard.take_recently_stopped(&id_bg);
                    let cb = guard.take_done_callback(&id_bg);
                    (rec, cb)
                };
                if let (Some(rec), Some(cb)) = (finished, done_cb) {
                    cb(rec);
                }
            }
        }
    });

    res
}

/// Captures loopback page screenshots requested by a completed task (`SCREENSHOT: http://localhost...`).
pub fn capture_task_shots(urls: &[String]) -> Vec<String> {
    urls.iter()
        .take(3)
        .filter_map(|u| shoot_local_page(u, ShotOpts::default(), None))
        .collect()
}

#[derive(Debug, Clone)]
pub struct InteractiveTurnOpts {
    pub kind: RpcProtocolKind,
    pub cwd: String,
    pub prompt: String,
    pub model: String,
    pub resume_sid: Option<String>,
    pub timeout: Duration,
}

fn normalize_task_sid(agent: &str, sid: &str) -> String {
    if sid.is_empty() || agent == "claude" || sid.starts_with(&format!("{agent}:")) {
        sid.to_owned()
    } else {
        format!("{agent}:{sid}")
    }
}

async fn request_while_draining_events(
    rpc: &AgentRpcClient,
    method: &str,
    params: Value,
    timeout: Duration,
    events_rx: &mut tokio::sync::mpsc::Receiver<RpcSessionEvent>,
) -> anyhow::Result<Value> {
    let req_fut = rpc.request(method, params, Some(timeout));
    tokio::pin!(req_fut);
    let res = loop {
        tokio::select! {
            biased;
            res = &mut req_fut => break res,
            ev = events_rx.recv() => {
                if ev.is_none() {
                    break req_fut.await;
                }
                // Discard historical replay notifications emitted during session/load or thread/resume.
            }
        }
    };
    while events_rx.try_recv().is_ok() {}
    res
}

/// Runs an interactive Codex (`app-server`) or ACP (`agy --acp`, `opencode acp`) turn
/// over `AgentRpcClient`, bridging server permission requests through `on_permission`.
pub async fn run_interactive_rpc_turn<F, Fut, S, P>(
    rpc: &AgentRpcClient,
    opts: InteractiveTurnOpts,
    events_rx: &mut tokio::sync::mpsc::Receiver<RpcSessionEvent>,
    mut on_permission: F,
    mut on_sid: S,
    mut on_step: P,
) -> anyhow::Result<String>
where
    F: FnMut(Value, String, String, Value, Vec<(String, String)>) -> Fut,
    Fut: std::future::Future<Output = ApprovalReply>,
    S: FnMut(String),
    P: FnMut(String),
{
    let init_params = match opts.kind {
        RpcProtocolKind::CodexAppServer => json!({
            "clientInfo": { "name": "agents-station", "version": "0.1.0" },
        }),
        RpcProtocolKind::Acp => json!({
            "protocolVersion": 1,
            "clientInfo": { "name": "agents-station", "version": "0.1.0" },
        }),
    };
    rpc.request("initialize", init_params, Some(Duration::from_secs(10)))
        .await?;
    let acp_session_id = match opts.kind {
        RpcProtocolKind::CodexAppServer => {
            let _ = rpc.notify("initialized", None).await;
            let bare_resume = opts
                .resume_sid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.strip_prefix("codex:").unwrap_or(s));
            let thread = if let Some(rsid) = bare_resume {
                match request_while_draining_events(
                    rpc,
                    "thread/resume",
                    json!({ "threadId": rsid, "cwd": opts.cwd }),
                    Duration::from_secs(10),
                    events_rx,
                )
                .await
                {
                    Ok(v) => v,
                    Err(_) => {
                        rpc.request(
                            "thread/start",
                            json!({ "cwd": opts.cwd }),
                            Some(Duration::from_secs(10)),
                        )
                        .await?
                    }
                }
            } else {
                rpc.request(
                    "thread/start",
                    json!({ "cwd": opts.cwd }),
                    Some(Duration::from_secs(10)),
                )
                .await?
            };
            let thread_id = thread
                .get("thread")
                .and_then(|t| t.get("id"))
                .or_else(|| thread.get("threadId"))
                .and_then(Value::as_str)
                .or(bare_resume)
                .unwrap_or("")
                .to_owned();
            if !thread_id.is_empty() {
                on_sid(thread_id.clone());
            }
            let mut turn_params = json!({
                "threadId": thread_id,
                "input": [{ "type": "text", "text": opts.prompt }],
            });
            if !opts.model.is_empty() {
                turn_params["model"] = json!(opts.model);
            }
            let _ = rpc
                .request("turn/start", turn_params, Some(Duration::from_secs(15)))
                .await?;
            None
        }
        RpcProtocolKind::Acp => {
            let bare_resume = opts
                .resume_sid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| {
                    s.strip_prefix("opencode:")
                        .or_else(|| s.strip_prefix("antigravity:"))
                        .unwrap_or(s)
                });
            let sess = if let Some(rsid) = bare_resume {
                match request_while_draining_events(
                    rpc,
                    "session/load",
                    json!({ "sessionId": rsid, "cwd": opts.cwd, "mcpServers": [] }),
                    Duration::from_secs(10),
                    events_rx,
                )
                .await
                {
                    Ok(v) => v,
                    Err(_) => {
                        rpc.request(
                            "session/new",
                            json!({ "cwd": opts.cwd, "mcpServers": [] }),
                            Some(Duration::from_secs(10)),
                        )
                        .await?
                    }
                }
            } else {
                rpc.request(
                    "session/new",
                    json!({ "cwd": opts.cwd, "mcpServers": [] }),
                    Some(Duration::from_secs(10)),
                )
                .await?
            };
            let session_id = sess
                .get("sessionId")
                .and_then(Value::as_str)
                .or(bare_resume)
                .unwrap_or("")
                .to_owned();
            if !session_id.is_empty() {
                on_sid(session_id.clone());
            }
            Some(session_id)
        }
    };

    let mut text = String::new();
    let deadline = tokio::time::Instant::now() + opts.timeout;
    let prompt_fut = async {
        if let Some(sid) = acp_session_id {
            rpc.request(
                "session/prompt",
                json!({
                    "sessionId": sid,
                    "cwd": opts.cwd,
                    "prompt": [{ "type": "text", "text": opts.prompt }],
                }),
                Some(opts.timeout),
            )
            .await
        } else {
            std::future::pending().await
        }
    };
    tokio::pin!(prompt_fut);

    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            anyhow::bail!("RPC turn timed out");
        }
        enum NextItem {
            PromptDone(anyhow::Result<Value>),
            Event(Option<RpcSessionEvent>),
            TimedOut,
        }
        let item = tokio::select! {
            biased;
            ev = tokio::time::timeout(rem, events_rx.recv()) => match ev {
                Ok(e) => NextItem::Event(e),
                Err(_) => NextItem::TimedOut,
            },
            res = &mut prompt_fut, if opts.kind == RpcProtocolKind::Acp => {
                NextItem::PromptDone(res)
            }
        };
        match item {
            NextItem::PromptDone(res) => {
                res?;
                while let Ok(ev) = events_rx.try_recv() {
                    match ev {
                        RpcSessionEvent::MessageChunk { text: chunk } => text.push_str(&chunk),
                        RpcSessionEvent::Step { tool, input, .. } => {
                            on_step(format_step_label(&tool, &input));
                        }
                        RpcSessionEvent::StepDone { failed: true, .. } => {
                            on_step("⚠️ Tool failed".to_owned());
                        }
                        _ => {}
                    }
                }
                return Ok(text);
            }
            NextItem::Event(Some(RpcSessionEvent::MessageChunk { text: chunk })) => {
                text.push_str(&chunk);
            }
            NextItem::Event(Some(RpcSessionEvent::Step { tool, input, .. })) => {
                on_step(format_step_label(&tool, &input));
            }
            NextItem::Event(Some(RpcSessionEvent::StepDone { failed, .. })) => {
                if failed {
                    on_step("⚠️ Tool failed".to_owned());
                }
            }
            NextItem::Event(Some(RpcSessionEvent::PermissionRequest {
                req_id,
                method,
                tool,
                input,
                options,
            })) => {
                let decision = on_permission(req_id.clone(), method, tool, input, options).await;
                let _ = rpc.respond_approval(req_id, decision).await;
            }
            NextItem::Event(Some(RpcSessionEvent::TurnCompleted { error, .. })) => {
                if let Some(err) = error {
                    anyhow::bail!("{err}");
                }
                return Ok(text);
            }
            NextItem::Event(Some(RpcSessionEvent::Closed { error })) => {
                if let Some(err) = error
                    && text.is_empty()
                {
                    anyhow::bail!("{err}");
                }
                return Ok(text);
            }
            NextItem::Event(None) => return Ok(text),
            NextItem::TimedOut => anyhow::bail!("RPC turn timed out"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_command_preserves_interleaved_task_reservation() {
        let dir = tempfile::tempdir().unwrap();
        for fail_spawn in [false, true] {
            let tasks = Arc::new(Mutex::new(TaskManager::new()));
            let tasks_weak = Arc::downgrade(&tasks);
            let other = TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "independent task".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            };
            let missing_program = dir.path().join("missing-agent.exe");
            tasks
                .lock()
                .unwrap()
                .set_command_override(Arc::new(move |_, _| {
                    let registered = tasks_weak
                        .upgrade()
                        .unwrap()
                        .lock()
                        .unwrap()
                        .validate_and_register(other.clone(), 2_000);
                    assert_eq!(registered["ok"], true);
                    fail_spawn.then(|| TaskCommandSpec {
                        program: missing_program.clone(),
                        args: Vec::new(),
                        stdin_payload: None,
                    })
                }));

            let result = TaskManager::dispatch_work(
                Arc::clone(&tasks),
                WorkRequest {
                    dir: dir.path().to_string_lossy().into_owned(),
                    text: "failed task".into(),
                    agent: "claude".into(),
                    ..Default::default()
                },
                1_000,
                None,
                None,
            );

            assert_eq!(result["code"], "noAgent");
            let guard = tasks.lock().unwrap();
            assert_eq!(
                guard.recent.iter().copied().collect::<Vec<_>>(),
                vec![2_000]
            );
            assert_eq!(guard.list().len(), 1);
            assert_eq!(guard.list()[0].text, "independent task");
        }
    }

    #[test]
    fn concurrent_finished_threads_serialize_and_preserve_both_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut tasks = TaskManager::new();
        let registered = tasks.validate_and_register(
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "persist".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1,
        );
        let mut record = tasks
            .finish(registered["task"]["id"].as_str().unwrap())
            .unwrap();
        record.sid = Some("sid".into());
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let lock = THREADS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let writers: Vec<_> = ["first", "second"]
            .into_iter()
            .map(|key| {
                let barrier = Arc::clone(&barrier);
                let done_tx = done_tx.clone();
                let data_dir = dir.path().to_path_buf();
                let record = record.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    persist_finished_thread(&Some(data_dir), &Some(key.to_owned()), &Some(record));
                    done_tx.send(()).unwrap();
                })
            })
            .collect();
        barrier.wait();
        let serialized = done_rx.recv_timeout(Duration::from_millis(250)).is_err();
        drop(lock);
        for writer in writers {
            writer.join().unwrap();
        }

        assert!(
            serialized,
            "thread metadata writes must acquire the shared lock"
        );
        let threads = load_threads(dir.path(), crate::state::sessions::now_ms());
        assert_eq!(threads.len(), 2);
        assert_eq!(threads["first"].sid, "sid");
        assert_eq!(threads["second"].sid, "sid");
    }

    #[test]
    fn finished_thread_timestamp_uses_completion_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut tasks = TaskManager::new();
        let registered = tasks.validate_and_register(
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "persist".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1,
        );
        let mut record = tasks
            .finish(registered["task"]["id"].as_str().unwrap())
            .unwrap();
        record.sid = Some("sid".into());
        let before = crate::state::sessions::now_ms();
        persist_finished_thread(
            &Some(dir.path().to_path_buf()),
            &Some("thread".into()),
            &Some(record),
        );
        let threads = load_threads(dir.path(), crate::state::sessions::now_ms());
        let thread = threads
            .get("thread")
            .expect("finished thread must remain resumable at completion");
        assert_eq!(thread.sid, "sid");
        assert!(thread.at >= before);
    }

    #[test]
    fn task_manager_validates_agent_model_dir_and_caps() {
        let dir = tempfile::tempdir().unwrap();
        let mut tm = TaskManager::new();

        let bad_model = tm.validate_and_register(
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "do work".into(),
                agent: "zcode".into(),
                model: "gpt-5".into(),
                fork: false,
            },
            1000,
        );
        assert_eq!(bad_model["code"], "badModel");

        let ok = tm.validate_and_register(
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "fix bug with sk-1234567890".into(),
                agent: "claude".into(),
                model: "sonnet".into(),
                fork: false,
            },
            2000,
        );
        assert_eq!(ok["ok"], true);
        let id = ok["task"]["id"].as_str().unwrap().to_owned();
        assert!(!ok["task"]["text"].as_str().unwrap().contains("sk-1234567890"));
        assert!(tm.finish(&id).is_some());
        assert!(tm.list().is_empty());
    }

    #[test]
    fn command_builder_isolates_leading_dash_prompt_supports_fork_acp_and_requires_is_dir() {
        let dir = tempfile::tempdir().unwrap();
        let file_not_dir = dir.path().join("plain.txt");
        std::fs::write(&file_not_dir, "hi").unwrap();

        let mut tm = TaskManager::new();
        let non_dir = tm.validate_and_register(
            TaskStartRequest {
                dir: file_not_dir.to_string_lossy().into_owned(),
                text: "hello".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1000,
        );
        assert_eq!(non_dir["code"], "noDir", "file path must be rejected as non-dir");

        let cli = ResolvedCli {
            file: PathBuf::from("claude"),
            args: Vec::new(),
            protocol: None,
        };
        let spec = build_command_for_cli(
            &cli,
            &TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "--dangerously-skip-permissions evil".into(),
                agent: "claude".into(),
                model: "sonnet".into(),
                fork: true,
            },
        )
        .expect("claude spec");
        assert!(spec.args.contains(&"--fork-session".to_owned()));
        let sep_pos = spec
            .args
            .iter()
            .position(|a| a == "--")
            .expect("must include -- end-of-options before prompt");
        assert_eq!(spec.args[sep_pos + 1], "--dangerously-skip-permissions evil");

        let acp_cli = ResolvedCli {
            file: PathBuf::from("agy"),
            args: Vec::new(),
            protocol: Some("acp".into()),
        };
        let acp_spec = build_command_for_cli(
            &acp_cli,
            &TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "check repo".into(),
                agent: "antigravity".into(),
                model: String::new(),
                fork: false,
            },
        )
        .expect("acp spec");
        let stdin = acp_spec
            .stdin_payload
            .expect("antigravity ACP must send JSON-RPC initialize + prompt on stdin");
        assert!(stdin.contains("\"method\":\"initialize\""));
        assert!(stdin.contains("check repo"));
    }

    #[tokio::test]
    async fn start_and_spawn_drains_large_stdout_without_deadlocking_and_enforces_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let tm = Arc::new(Mutex::new(TaskManager::new()));

        // 1. Emit > 16 KB to stdout (exceeds 4 KB Windows pipe buffer!) + shots & choices
        let big_file = dir.path().join("big.txt");
        let mut payload = "X".repeat(20_000);
        payload.push_str("\nSCREENSHOT: http://localhost:3000/ui\n1. First\n2. Second\n");
        std::fs::write(&big_file, &payload).unwrap();
        let big_path = big_file.clone();
        #[cfg(windows)]
        let big_cmd = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("cmd.exe"),
                args: vec!["/C".into(), "type".into(), big_path.to_string_lossy().into_owned()],
                stdin_payload: None,
            })
        };
        #[cfg(not(windows))]
        let big_cmd = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("cat"),
                args: vec![big_path.to_string_lossy().into_owned()],
                stdin_payload: None,
            })
        };
        tm.lock().unwrap().set_command_override(Arc::new(big_cmd));

        let res = start_and_spawn(
            Arc::clone(&tm),
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "emit big output".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1000,
            None,
        );
        assert_eq!(res["ok"], true);
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        while !tm.lock().unwrap().list().is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "large stdout child deadlocked instead of draining concurrently"
            );
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
        {
            let g = tm.lock().unwrap();
            let last = g.recent_completed().last().copied().expect("completed record");
            assert_eq!(last.status, "done");
            assert_eq!(last.shots, vec!["http://localhost:3000/ui"]);
            assert_eq!(last.choices.len(), 2);
        }

        // 2. Timeout kills slow child and frees concurrency slot
        #[cfg(windows)]
        let slow_cmd = |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("ping.exe"),
                args: vec!["-n".into(), "15".into(), "127.0.0.1".into()],
                stdin_payload: None,
            })
        };
        #[cfg(not(windows))]
        let slow_cmd = |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("sleep"),
                args: vec!["15".into()],
                stdin_payload: None,
            })
        };
        {
            let mut g = tm.lock().unwrap();
            g.set_timeout(std::time::Duration::from_millis(200));
            g.set_command_override(Arc::new(slow_cmd));
        }
        let res2 = start_and_spawn(
            Arc::clone(&tm),
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "slow task".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            2000,
            None,
        );
        assert_eq!(res2["ok"], true);
        let deadline2 = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        while !tm.lock().unwrap().list().is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline2,
                "timed-out child must be killed and release concurrency slot"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let last2 = tm.lock().unwrap().recent_completed().last().copied().unwrap().clone();
        assert_eq!(last2.status, "timeout");
    }

    #[tokio::test]
    async fn start_and_spawn_cancels_blocked_large_stdin_write_on_timeout_and_stop() {
        let dir = tempfile::tempdir().unwrap();
        let tm = Arc::new(Mutex::new(TaskManager::new()));
        // 256 KB payload exceeds OS pipe buffer (4-64 KB) when child ignores stdin.
        let large_stdin = "S".repeat(256 * 1024);

        let payload_a = large_stdin.clone();
        #[cfg(windows)]
        let stall_cmd_a = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("ping.exe"),
                args: vec!["-n".into(), "15".into(), "127.0.0.1".into()],
                stdin_payload: Some(payload_a.clone()),
            })
        };
        #[cfg(not(windows))]
        let stall_cmd_a = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("sleep"),
                args: vec!["15".into()],
                stdin_payload: Some(payload_a.clone()),
            })
        };

        // 1. Timeout must cancel the blocked stdin write, kill child, and free slot promptly.
        {
            let mut g = tm.lock().unwrap();
            g.set_timeout(Duration::from_millis(200));
            g.set_command_override(Arc::new(stall_cmd_a));
        }
        let res1 = start_and_spawn(
            Arc::clone(&tm),
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "blocked stdin timeout".into(),
                agent: "antigravity".into(),
                model: String::new(),
                fork: false,
            },
            1000,
            None,
        );
        assert_eq!(res1["ok"], true);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while !tm.lock().unwrap().list().is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "blocked large stdin write must not bypass timeout and wedge slot"
            );
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        let last1 = tm.lock().unwrap().recent_completed().last().copied().unwrap().clone();
        assert_eq!(last1.status, "timeout");

        // 2. Explicit stop() must also cancel a blocked large stdin write and free slot.
        let payload_b = large_stdin;
        #[cfg(windows)]
        let stall_cmd_b = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("ping.exe"),
                args: vec!["-n".into(), "15".into(), "127.0.0.1".into()],
                stdin_payload: Some(payload_b.clone()),
            })
        };
        #[cfg(not(windows))]
        let stall_cmd_b = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("sleep"),
                args: vec!["15".into()],
                stdin_payload: Some(payload_b.clone()),
            })
        };
        {
            let mut g = tm.lock().unwrap();
            g.set_timeout(Duration::from_secs(30));
            g.set_command_override(Arc::new(stall_cmd_b));
        }
        let res2 = start_and_spawn(
            Arc::clone(&tm),
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "blocked stdin stop".into(),
                agent: "antigravity".into(),
                model: String::new(),
                fork: false,
            },
            2000,
            None,
        );
        assert_eq!(res2["ok"], true);
        let id2 = res2["task"]["id"].as_str().unwrap().to_owned();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(tm.lock().unwrap().stop(&id2));
        assert!(tm.lock().unwrap().list().is_empty());

        // 3. Large bidirectional stdin -> stdout echo completes concurrently without deadlock.
        let echo_payload = "echo line ok hello world from stdin pipe\n".repeat(600);
        let payload_c = echo_payload.clone();
        #[cfg(windows)]
        let echo_cmd = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("findstr.exe"),
                args: vec!["hello".into()],
                stdin_payload: Some(payload_c.clone()),
            })
        };
        #[cfg(not(windows))]
        let echo_cmd = move |_req: &TaskStartRequest, _id: &str| {
            Some(TaskCommandSpec {
                program: PathBuf::from("cat"),
                args: Vec::new(),
                stdin_payload: Some(payload_c.clone()),
            })
        };
        {
            let mut g = tm.lock().unwrap();
            g.set_timeout(Duration::from_secs(5));
            g.set_command_override(Arc::new(echo_cmd));
        }
        let res3 = start_and_spawn(
            Arc::clone(&tm),
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "bidirectional large stdin stdout".into(),
                agent: "antigravity".into(),
                model: String::new(),
                fork: false,
            },
            3000,
            None,
        );
        assert_eq!(res3["ok"], true);
        let deadline3 = tokio::time::Instant::now() + Duration::from_secs(3);
        while !tm.lock().unwrap().list().is_empty() {
            assert!(
                tokio::time::Instant::now() < deadline3,
                "bidirectional large stdin/stdout child must complete concurrently without deadlocking"
            );
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        let last3 = tm.lock().unwrap().recent_completed().last().copied().unwrap().clone();
        assert_eq!(last3.status, "done");
        assert!(
            last3.result.starts_with("echo line ok"),
            "expected echoed stdout starting with 'echo line ok', got: {:?}",
            last3.result
        );
    }

    #[test]
    fn work_command_supports_stream_json_resume_images_and_thread_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let work_dir = dir.path().join("repo");
        std::fs::create_dir_all(&work_dir).unwrap();
        let cli = ResolvedCli {
            file: PathBuf::from("claude"),
            args: Vec::new(),
            protocol: None,
        };
        let png_data = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        let imgs = save_task_images(&data_dir, "t1", &[png_data.to_owned()]);
        assert_eq!(imgs.len(), 1);
        assert!(imgs[0].is_file());
        let spec = build_work_command(
            &cli,
            &WorkRequest {
                dir: work_dir.to_string_lossy().into_owned(),
                text: "Fix bug".into(),
                agent: "claude".into(),
                model: "sonnet".into(),
                fork: false,
                resume_sid: Some("sid-prev".into()),
                claude_config_dir: Some(dir.path().join("acct2")),
                images: vec![png_data.to_owned()],
                ..Default::default()
            },
            &imgs,
        )
        .expect("work command");
        assert!(spec.args.contains(&"stream-json".to_owned()));
        assert!(spec.args.contains(&"--verbose".to_owned()));
        assert!(spec.args.contains(&"--resume".to_owned()));
        let parsed = parse_stream_json_line(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"src/lib.rs"}}]}}"#,
        )
        .unwrap();
        assert!(parsed.step.unwrap().contains("lib.rs"));

        let mut threads = HashMap::new();
        threads.insert(
            "dir:/repo".to_owned(),
            ThreadEntry {
                sid: "sid-1".to_owned(),
                at: 29_999_000,
                running: false,
            },
        );
        threads.insert(
            "dir:/expired".to_owned(),
            ThreadEntry {
                sid: "sid-old".to_owned(),
                at: 1_000,
                running: false,
            },
        );
        save_threads(&data_dir, &threads, 30_000_000).unwrap();
        let reloaded = load_threads(&data_dir, 30_000_000);
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded.get("dir:/repo").unwrap().sid, "sid-1");
    }

    #[test]
    fn claude_settings_uses_station_hook_binary_not_claude_exe() {
        let dir = tempfile::tempdir().unwrap();
        let cli = ResolvedCli {
            file: PathBuf::from(r"C:\Users\me\AppData\Roaming\npm\claude.exe"),
            args: Vec::new(),
            protocol: None,
        };
        let req = WorkRequest {
            dir: dir.path().to_string_lossy().into_owned(),
            text: "Run tests".into(),
            agent: "claude".into(),
            port: Some(4310),
            task_id: Some("job_42".into()),
            station_exe: Some(PathBuf::from(r"C:\Program Files\AgentsStation\agents-station.exe")),
            ..Default::default()
        };
        let spec = build_work_command(&cli, &req, &[]).expect("print spec");
        let settings_idx = spec.args.iter().position(|a| a == "--settings").expect("--settings");
        let parsed: Value = serde_json::from_str(&spec.args[settings_idx + 1]).expect("valid json");
        let cmd = parsed["hooks"]["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .expect("hook command");
        assert!(
            cmd.contains("agents-station.exe\" hook") || cmd.contains("agents-station.exe hook"),
            "hook settings must invoke agents-station.exe hook, got: {cmd}"
        );
        assert!(
            !cmd.contains("claude.exe"),
            "hook settings must NEVER invoke claude.exe as hook binary: {cmd}"
        );
        assert!(
            cmd.contains("task=job_42"),
            "print_settings must pass actual task_id: {cmd}"
        );
    }

    #[tokio::test]
    async fn run_interactive_rpc_turn_handles_acp_permission_and_streams_reply() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let (client_in, mut server_out) = tokio::io::duplex(4096);
        let (server_in, client_out) = tokio::io::duplex(4096);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let rpc = AgentRpcClient::from_streams(RpcProtocolKind::Acp, client_out, client_in, tx);

        let peer = tokio::spawn(async move {
            let mut reader = BufReader::new(server_in);
            let mut line = String::new();

            reader.read_line(&mut line).await.unwrap();
            let init_req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(init_req["method"], "initialize");
            server_out
                .write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": init_req["id"], "result": {} })).as_bytes())
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let sess_req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(sess_req["method"], "session/new");
            server_out
                .write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": sess_req["id"], "result": { "sessionId": "acp-1" } })).as_bytes())
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let prompt_req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(prompt_req["method"], "session/prompt");

            let perm_req = json!({
                "jsonrpc": "2.0",
                "id": 55,
                "method": "session/request_permission",
                "params": {
                    "toolCall": { "title": "cargo test", "kind": "execute", "rawInput": { "command": "cargo test" } },
                    "options": [
                        { "optionId": "allow-once", "kind": "allow_once", "name": "Allow once" },
                        { "optionId": "reject-once", "kind": "reject_once", "name": "Deny" }
                    ]
                }
            });
            server_out.write_all(format!("{perm_req}\n").as_bytes()).await.unwrap();
            server_out.flush().await.unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let perm_reply: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(perm_reply["id"], 55);
            assert_eq!(perm_reply["result"]["outcome"]["optionId"], "allow-once");

            let chunk = json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": { "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "All passed" } } }
            });
            let done = json!({ "jsonrpc": "2.0", "method": "turn/completed", "params": { "turn": { "status": "completed" } } });
            server_out.write_all(format!("{chunk}\n{done}\n").as_bytes()).await.unwrap();
            server_out.flush().await.unwrap();
        });

        let mut perm_tools = Vec::new();
        let text = run_interactive_rpc_turn(
            &rpc,
            InteractiveTurnOpts {
                kind: RpcProtocolKind::Acp,
                cwd: "C:/repo".into(),
                prompt: "run test".into(),
                model: String::new(),
                resume_sid: None,
                timeout: Duration::from_secs(5),
            },
            &mut rx,
            |_req_id, _method, tool, _input, _opts| {
                perm_tools.push(tool);
                async { ApprovalReply::Allow }
            },
            |_| {},
            |_| {},
        )
        .await
        .unwrap();

        peer.await.unwrap();
        assert_eq!(perm_tools, vec!["bash"]);
        assert_eq!(text, "All passed");
    }

    #[tokio::test]
    async fn backgrounded_task_stays_running_until_watcher_ends() {
        let dir = tempfile::tempdir().unwrap();
        let work_dir = dir.path().join("repo");
        std::fs::create_dir_all(&work_dir).unwrap();

        let out_file = dir.path().join("bg_out.txt");
        std::fs::write(&out_file, "Session backgrounded · ab12cd34\n").unwrap();
        let tm = Arc::new(Mutex::new(TaskManager::new()));
        {
            let mut guard = tm.lock().unwrap();
            let out_str = out_file.to_string_lossy().into_owned();
            guard.set_command_override(Arc::new(move |_, _| {
                Some(TaskCommandSpec {
                    program: PathBuf::from(if cfg!(windows) { "cmd" } else { "cat" }),
                    args: if cfg!(windows) {
                        vec!["/c".into(), "type".into(), out_str.clone()]
                    } else {
                        vec![out_str.clone()]
                    },
                    stdin_payload: None,
                })
            }));
        }

        let done_hits: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let hits_cb = Arc::clone(&done_hits);
        let on_done: OnTaskDone = Arc::new(move |rec| {
            hits_cb.lock().unwrap().push((rec.id, rec.status));
        });
        let res = TaskManager::dispatch_work_with_permissions(
            Arc::clone(&tm),
            WorkRequest {
                dir: work_dir.to_string_lossy().into_owned(),
                text: "run bg job".into(),
                agent: "claude".into(),
                use_bg: true,
                ..Default::default()
            },
            1_000,
            None,
            Some(on_done),
            None,
        );
        assert_eq!(res["ok"], true);
        let tid = res["task"]["id"].as_str().unwrap().to_owned();

        let mut parked_bg = false;
        for _ in 0..80 {
            {
                let g = tm.lock().unwrap();
                if g.has_tracked_bg_jobs() {
                    let rec = g.get(&tid).expect("bg task must remain in running");
                    assert_eq!(rec.mode, "bg");
                    assert_eq!(rec.status, "running");
                    parked_bg = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(parked_bg, "backgrounded task must register in bg_watcher without completing early");
        assert!(done_hits.lock().unwrap().is_empty(), "on_done must not fire when bg process hands off");

        let (_evs, completions) = tm.lock().unwrap().poll_bg_rows_with_completions(
            &[json!({ "id": "ab12cd34", "sessionId": "sid-bg-77", "state": "done" })],
            25_000,
        );
        for (rec, cb) in completions {
            cb(rec);
        }
        assert_eq!(done_hits.lock().unwrap().as_slice(), &[(tid.clone(), "done".to_owned())]);
        assert!(tm.lock().unwrap().get(&tid).is_none());
    }

    #[tokio::test]
    async fn timeout_and_stop_finalize_work_cards_via_on_done() {
        let dir = tempfile::tempdir().unwrap();
        let work_dir = dir.path().join("repo");
        std::fs::create_dir_all(&work_dir).unwrap();

        let sleep_cmd = || -> Option<TaskCommandSpec> {
            Some(TaskCommandSpec {
                program: PathBuf::from(if cfg!(windows) { "ping" } else { "sleep" }),
                args: if cfg!(windows) {
                    vec!["-n".into(), "6".into(), "127.0.0.1".into()]
                } else {
                    vec!["5".into()]
                },
                stdin_payload: None,
            })
        };

        // 1. Timeout invokes on_done with status = "failed"
        let tm_to = Arc::new(Mutex::new(TaskManager::new()));
        {
            let mut g = tm_to.lock().unwrap();
            g.set_timeout(Duration::from_millis(80));
            g.set_command_override(Arc::new(move |_, _| sleep_cmd()));
        }
        let hits_to: Arc<Mutex<Vec<(String, String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let hits_to_cb = Arc::clone(&hits_to);
        let res_to = TaskManager::dispatch_work_with_permissions(
            Arc::clone(&tm_to),
            WorkRequest {
                dir: work_dir.to_string_lossy().into_owned(),
                text: "slow job".into(),
                agent: "claude".into(),
                ..Default::default()
            },
            1_000,
            None,
            Some(Arc::new(move |rec| {
                hits_to_cb.lock().unwrap().push((rec.id, rec.status, rec.error));
            })),
            None,
        );
        let tid_to = res_to["task"]["id"].as_str().unwrap().to_owned();
        for _ in 0..60 {
            if !hits_to.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(
            hits_to.lock().unwrap().as_slice(),
            &[(tid_to, "failed".to_owned(), "Task timed out".to_owned())]
        );

        // 2. Stop invokes on_done with status = "stopped"
        let tm_st = Arc::new(Mutex::new(TaskManager::new()));
        {
            let mut g = tm_st.lock().unwrap();
            g.set_timeout(Duration::from_secs(10));
            g.set_command_override(Arc::new(move |_, _| sleep_cmd()));
        }
        let hits_st: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let hits_st_cb = Arc::clone(&hits_st);
        let res_st = TaskManager::dispatch_work_with_permissions(
            Arc::clone(&tm_st),
            WorkRequest {
                dir: work_dir.to_string_lossy().into_owned(),
                text: "stop job".into(),
                agent: "claude".into(),
                ..Default::default()
            },
            2_000,
            None,
            Some(Arc::new(move |rec| {
                hits_st_cb.lock().unwrap().push((rec.id, rec.status));
            })),
            None,
        );
        let tid_st = res_st["task"]["id"].as_str().unwrap().to_owned();
        assert!(tm_st.lock().unwrap().stop(&tid_st));
        for _ in 0..60 {
            if !hits_st.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(hits_st.lock().unwrap().as_slice(), &[(tid_st, "stopped".to_owned())]);
    }

    #[test]
    fn build_work_command_separates_claude_non_bg_prompt_and_rejects_flag_sid() {
        let cli = ResolvedCli {
            file: PathBuf::from("claude"),
            args: vec![],
            protocol: None,
        };
        let req = WorkRequest {
            dir: ".".into(),
            text: "--dangerously-skip-permissions pwn".into(),
            agent: "claude".into(),
            use_bg: false,
            ..Default::default()
        };
        let spec = build_work_command(&cli, &req, &[]).expect("valid spec");
        let dash_pos = spec.args.iter().position(|a| a == "--").expect("must include --");
        assert_eq!(
            spec.args.get(dash_pos + 1).map(String::as_str),
            Some("--dangerously-skip-permissions pwn")
        );

        let bad_sid_req = WorkRequest {
            dir: ".".into(),
            text: "hello".into(),
            agent: "claude".into(),
            resume_sid: Some("--dangerously-skip-permissions".into()),
            ..Default::default()
        };
        assert!(build_work_command(&cli, &bad_sid_req, &[]).is_none());
    }

    #[tokio::test]
    async fn acp_interactive_turn_completes_on_session_prompt_response_without_turn_completed() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let (client_in, mut server_out) = tokio::io::duplex(4096);
        let (server_in, client_out) = tokio::io::duplex(4096);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let rpc = AgentRpcClient::from_streams(RpcProtocolKind::Acp, client_out, client_in, tx);

        let peer = tokio::spawn(async move {
            let mut reader = BufReader::new(server_in);
            let mut line = String::new();

            reader.read_line(&mut line).await.unwrap();
            let init_req: Value = serde_json::from_str(line.trim()).unwrap();
            server_out
                .write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": init_req["id"], "result": {} })).as_bytes())
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let sess_req: Value = serde_json::from_str(line.trim()).unwrap();
            server_out
                .write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": sess_req["id"], "result": { "sessionId": "acp-resp-1" } })).as_bytes())
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let prompt_req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(prompt_req["method"], "session/prompt");

            let step = json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": { "update": { "sessionUpdate": "tool_call", "toolCallId": "tc1", "kind": "execute", "title": "Bash", "rawInput": { "command": "cargo test" } } }
            });
            let chunk = json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": { "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Done via response" } } }
            });
            let done_resp = json!({
                "jsonrpc": "2.0",
                "id": prompt_req["id"],
                "result": { "stopReason": "end_turn" }
            });
            server_out
                .write_all(format!("{step}\n{chunk}\n{done_resp}\n").as_bytes())
                .await
                .unwrap();
            server_out.flush().await.unwrap();
            // Keep stream open so Closed does not artificially unblock wait.
            tokio::time::sleep(Duration::from_millis(800)).await;
        });

        let mut got_sid = None;
        let mut got_steps = Vec::new();
        let text = run_interactive_rpc_turn(
            &rpc,
            InteractiveTurnOpts {
                kind: RpcProtocolKind::Acp,
                cwd: "C:/repo".into(),
                prompt: "run check".into(),
                model: String::new(),
                resume_sid: None,
                timeout: Duration::from_secs(2),
            },
            &mut rx,
            |_req_id, _method, _tool, _input, _opts| async { ApprovalReply::Allow },
            |sid| got_sid = Some(sid),
            |step| got_steps.push(step),
        )
        .await
        .expect("ACP turn must complete on session/prompt response");
        assert_eq!(text, "Done via response");
        assert_eq!(got_sid.as_deref(), Some("acp-resp-1"));
        assert!(!got_steps.is_empty(), "on_step must receive RPC tool steps");
        peer.abort();
    }

    #[test]
    fn stop_before_mark_backgrounded_does_not_leak_bg_watcher_and_fires_on_done_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut tm = TaskManager::new();
        let reg = tm.validate_and_register(
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "bg race".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1_000,
        );
        let id = reg["task"]["id"].as_str().unwrap().to_owned();
        let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let hits_cb = Arc::clone(&hits);
        let cb: OnTaskDone = Arc::new(move |rec| {
            hits_cb.lock().unwrap().push(rec.status);
        });

        let (ok, _, stopped_rec, _) = tm.stop_with_meta(&id);
        assert!(ok);
        if let Some(r) = stopped_rec {
            cb(r);
        }

        let marked = tm.mark_backgrounded(&id, "deadbg99".into(), 1_500, Some(cb), None, None);
        assert!(!marked, "mark_backgrounded must return false after stop");
        assert!(
            !tm.has_tracked_bg_jobs(),
            "stopped task must not leak into bg_watcher on late mark_backgrounded"
        );
        let (_, completions) = tm.poll_bg_rows_with_completions(
            &[json!({ "id": "deadbg99", "state": "done" })],
            3_000,
        );
        for (rec, c) in completions {
            c(rec);
        }
        assert_eq!(hits.lock().unwrap().as_slice(), &["stopped".to_owned()]);
    }

    #[tokio::test]
    async fn start_and_spawn_invokes_on_done_when_killed() {
        let dir = tempfile::tempdir().unwrap();
        let tm = Arc::new(Mutex::new(TaskManager::new()));
        {
            let mut g = tm.lock().unwrap();
            g.set_timeout(Duration::from_secs(10));
            g.set_command_override(Arc::new(|_, _| {
                Some(TaskCommandSpec {
                    program: PathBuf::from(if cfg!(windows) { "ping" } else { "sleep" }),
                    args: if cfg!(windows) {
                        vec!["-n".into(), "6".into(), "127.0.0.1".into()]
                    } else {
                        vec!["5".into()]
                    },
                    stdin_payload: None,
                })
            }));
        }
        let hits: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let hits_cb = Arc::clone(&hits);
        let res = start_and_spawn(
            Arc::clone(&tm),
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "kill me".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1_000,
            Some(Arc::new(move |rec| {
                hits_cb.lock().unwrap().push((rec.id, rec.status));
            })),
        );
        let tid = res["task"]["id"].as_str().unwrap().to_owned();
        assert!(tm.lock().unwrap().stop(&tid));
        for _ in 0..60 {
            if !hits.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(hits.lock().unwrap().as_slice(), &[(tid, "stopped".to_owned())]);
    }

    #[tokio::test]
    async fn acp_session_load_drains_over_64_replay_events_without_deadlock_or_pollution() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let (client_in, mut server_out) = tokio::io::duplex(65536);
        let (server_in, client_out) = tokio::io::duplex(65536);
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let rpc = AgentRpcClient::from_streams(RpcProtocolKind::Acp, client_out, client_in, tx);

        let peer = tokio::spawn(async move {
            let mut reader = BufReader::new(server_in);
            let mut line = String::new();

            reader.read_line(&mut line).await.unwrap();
            let init_req: Value = serde_json::from_str(line.trim()).unwrap();
            server_out
                .write_all(
                    format!("{}\n", json!({ "jsonrpc": "2.0", "id": init_req["id"], "result": {} }))
                        .as_bytes(),
                )
                .await
                .unwrap();
            server_out.flush().await.unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let load_req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(load_req["method"], "session/load");
            for i in 0..100 {
                let replay = json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": { "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": format!("OLD {i} ") } } }
                });
                server_out
                    .write_all(format!("{replay}\n").as_bytes())
                    .await
                    .unwrap();
            }
            server_out.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            let load_resp = json!({
                "jsonrpc": "2.0",
                "id": load_req["id"],
                "result": { "sessionId": "acp-load-1" }
            });
            server_out
                .write_all(format!("{load_resp}\n").as_bytes())
                .await
                .unwrap();
            server_out.flush().await.unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            let prompt_req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(prompt_req["method"], "session/prompt");
            let new_chunk = json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": { "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "NEW" } } }
            });
            let done_resp = json!({
                "jsonrpc": "2.0",
                "id": prompt_req["id"],
                "result": { "stopReason": "end_turn" }
            });
            server_out
                .write_all(format!("{new_chunk}\n{done_resp}\n").as_bytes())
                .await
                .unwrap();
            server_out.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(800)).await;
        });

        let turn_res = tokio::time::timeout(
            Duration::from_secs(3),
            run_interactive_rpc_turn(
                &rpc,
                InteractiveTurnOpts {
                    kind: RpcProtocolKind::Acp,
                    cwd: "C:/repo".into(),
                    prompt: "new prompt".into(),
                    model: String::new(),
                    resume_sid: Some("acp-load-1".into()),
                    timeout: Duration::from_secs(3),
                },
                &mut rx,
                |_req_id, _method, _tool, _input, _opts| async { ApprovalReply::Allow },
                |_sid| {},
                |_step| {},
            ),
        )
        .await
        .expect("session/load must not deadlock when >64 replay updates arrive")
        .expect("session/load turn must succeed");

        assert_eq!(turn_res, "NEW");
        assert!(!turn_res.contains("OLD"));
        peer.abort();
    }

    #[test]
    fn stop_vs_finished_race_fires_on_done_exactly_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = tempfile::tempdir().unwrap();
        let mut guard = TaskManager::new();
        let reg = guard.validate_and_register(
            TaskStartRequest {
                dir: dir.path().to_string_lossy().into_owned(),
                text: "race test".into(),
                agent: "claude".into(),
                model: String::new(),
                fork: false,
            },
            1_000,
        );
        let id = reg["task"]["id"].as_str().unwrap().to_owned();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&hits);
        guard.done_callbacks.insert(
            id.clone(),
            Arc::new(move |_| {
                hits_cb.fetch_add(1, Ordering::SeqCst);
            }),
        );

        assert!(guard.stop(&id));
        let rec = guard
            .complete(&id, true, "ok", "")
            .or_else(|| guard.take_recently_stopped(&id));
        let cb = guard.take_done_callback(&id);
        if let (Some(r), Some(f)) = (rec, cb) {
            f(r);
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn build_command_for_cli_rejects_flag_model() {
        let cli = ResolvedCli {
            file: PathBuf::from("claude"),
            args: vec![],
            protocol: None,
        };
        let req = TaskStartRequest {
            dir: ".".into(),
            text: "hi".into(),
            agent: "claude".into(),
            model: "--dangerously-skip-permissions".into(),
            fork: false,
        };
        assert!(build_command_for_cli(&cli, &req).is_none());
    }

    #[test]
    fn interactive_rpc_prefixes_non_claude_rec_sid() {
        assert_eq!(normalize_task_sid("codex", "019c-abc"), "codex:019c-abc");
        assert_eq!(normalize_task_sid("codex", "codex:019c-abc"), "codex:019c-abc");
        assert_eq!(normalize_task_sid("claude", "uuid-1"), "uuid-1");
    }

    #[test]
    fn resolve_agent_cli_resolves_env_cmd_shim_and_rejects_raw_batch() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let node_bin = dir.path().join("node.exe");
        #[cfg(not(windows))]
        let node_bin = dir.path().join("node");
        std::fs::write(&node_bin, b"MZ").unwrap();

        let js = dir.path().join("codex.js");
        std::fs::write(&js, b"console.log('hi');").unwrap();
        let shim = dir.path().join("codex.cmd");
        std::fs::write(&shim, "\"%_prog%\" \"%dp0%\\codex.js\" %*\r\n").unwrap();

        // SAFETY: tests run with `--test-threads=1` and restore env before exit.
        unsafe { std::env::set_var("OFFICE_CODEX_BIN", &shim) };
        let resolved = resolve_agent_cli("codex").expect("shim override must resolve");
        assert_eq!(resolved.file, node_bin);
        assert_eq!(resolved.args, vec![js.to_string_lossy().into_owned()]);
        assert_eq!(resolved.protocol, None);

        let raw = dir.path().join("raw.cmd");
        std::fs::write(&raw, "@echo off\r\necho nope\r\n").unwrap();
        unsafe { std::env::set_var("OFFICE_CODEX_BIN", &raw) };
        assert!(resolve_agent_cli("codex").is_none(), "raw batch must not resolve");
        unsafe { std::env::remove_var("OFFICE_CODEX_BIN") };

        let agy_js = dir.path().join("agy.js");
        std::fs::write(&agy_js, b"console.log('acp');").unwrap();
        let agy_shim = dir.path().join("agy.cmd");
        std::fs::write(&agy_shim, "\"%_prog%\" \"%dp0%\\agy.js\" %*\r\n").unwrap();
        unsafe { std::env::set_var("OFFICE_ANTIGRAVITY_BIN", &agy_shim) };
        let agy = resolve_agent_cli("antigravity").expect("agy shim override must resolve");
        assert_eq!(agy.file, node_bin);
        assert_eq!(agy.args, vec![agy_js.to_string_lossy().into_owned()]);
        assert_eq!(agy.protocol.as_deref(), Some("acp"));
        unsafe { std::env::remove_var("OFFICE_ANTIGRAVITY_BIN") };
    }
}
