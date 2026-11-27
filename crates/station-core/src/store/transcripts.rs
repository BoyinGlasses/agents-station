use crate::redact::{TOOL_INPUT_WIRE_MAX_STR_CHARS, redact, redact_and_clip_json_value};
use crate::shared::cache_clock::{ttl_ms, ttl_of};
use crate::store::usage::price_of;
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const CHUNK_BYTES: usize = 1024 * 1024;
const LOG_TAIL_MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TRACKED_FILES: usize = 256;
const MAX_DONE_SUBAGENTS: usize = 8;
const MAX_TODOS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentDelta {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub desc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub started_at: u64,
    pub seen_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    pub steps: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TranscriptDelta {
    pub session_id: String,
    pub transcript_path: PathBuf,
    pub todos: Vec<TodoItem>,
    pub has_todos: bool,
    pub ctx_tokens: Option<u64>,
    pub ctx_max: Option<u64>,
    pub ctx_pct: Option<f32>,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_ttl: Option<String>,
    pub cache_until_ms: Option<u64>,
    pub model: Option<String>,
    pub git_branch: Option<String>,
    pub active_subagents: Vec<SubagentDelta>,
    pub finished_subagents: Vec<SubagentDelta>,
    pub last_reply: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogItem {
    pub role: String,
    pub text: String,
    #[serde(default)]
    pub ts: u64,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_result: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Value>,
    #[serde(default)]
    pub imgs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StructuredLogResponse {
    pub ok: bool,
    pub items: Vec<LogItem>,
    pub total_items: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent_id: Option<String>,
}

#[derive(Debug, Default)]
struct FileCursor {
    offset: u64,
    #[allow(dead_code)]
    len: u64,
}

#[derive(Debug, Clone)]
struct TrackedTask {
    id: String,
    content: String,
    status: String,
}

#[derive(Debug, Default, Clone)]
struct SessionScanState {
    transcript_path: PathBuf,
    todos: Vec<TodoItem>,
    has_todos: bool,
    tasks: Vec<TrackedTask>,
    next_task_seq: usize,
    ctx_tokens: Option<u64>,
    ctx_max: Option<u64>,
    ctx_pct: Option<f32>,
    cache_read_tokens: u64,
    cache_creation_tokens: u64,
    cache_ttl: Option<String>,
    cache_until_ms: Option<u64>,
    model: Option<String>,
    git_branch: Option<String>,
    active_subagents: HashMap<String, SubagentDelta>,
    finished_subagents: VecDeque<SubagentDelta>,
    last_reply: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    title: Option<String>,
}

#[derive(Debug, Default)]
pub struct TranscriptScanner {
    files: HashMap<PathBuf, FileCursor>,
    order: VecDeque<PathBuf>,
    sessions: HashMap<String, SessionScanState>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn clip(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() && max_chars > 0 {
        let mut trimmed: String = head.chars().take(max_chars.saturating_sub(1)).collect();
        trimmed.push('…');
        trimmed
    } else {
        head
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_internal_tags(s: &str) -> String {
    static PATS: OnceLock<Vec<Regex>> = OnceLock::new();
    let pats = PATS.get_or_init(|| {
        [
            "system-reminder",
            "ide_selection",
            "ide_opened_file",
            "command-message",
            "command-name",
            "command-args",
            "local-command-stdout",
            "local-command-stderr",
            "local-command-caveat",
            "task-notification",
            "user-prompt-submit-hook",
            "agent-message",
        ]
        .into_iter()
        .filter_map(|tag| Regex::new(&format!(r"(?s)<{tag}\b[^>]*>.*?</{tag}>")).ok())
        .collect()
    });
    static PASTE_RE: OnceLock<Regex> = OnceLock::new();
    let paste_re = PASTE_RE.get_or_init(|| Regex::new(r"</?pasted_content\b[^>]*>").unwrap());
    let mut out = s.to_owned();
    for re in pats {
        out = re.replace_all(&out, "").into_owned();
    }
    paste_re.replace_all(&out, " ").into_owned()
}

fn normalize_todo_status(raw: Option<&str>) -> String {
    match raw.unwrap_or("pending") {
        "completed" | "done" => "done".to_owned(),
        "in_progress" | "doing" => "doing".to_owned(),
        _ => "todo".to_owned(),
    }
}

fn parse_record_ts(v: &Value) -> u64 {
    v.get("timestamp")
        .and_then(|t| match t {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => chrono::DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|dt| dt.timestamp_millis().max(0) as u64),
            _ => None,
        })
        .unwrap_or(0)
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn classify_block(name: &str, input: &Value) -> (&'static str, String, String) {
    let base_of = |key: &str| -> String {
        input
            .get(key)
            .and_then(Value::as_str)
            .and_then(|p| Path::new(p).file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned()
    };
    let desc = clip(
        &redact(&one_line(
            input.get("description").and_then(Value::as_str).unwrap_or(""),
        )),
        60,
    );
    match name {
        "Read" => ("read", base_of("file_path"), desc),
        "NotebookRead" => ("read", base_of("notebook_path"), desc),
        "Edit" | "MultiEdit" => ("edit", base_of("file_path"), desc),
        "NotebookEdit" => ("edit", base_of("notebook_path"), desc),
        "Write" => ("write", base_of("file_path"), desc),
        "Grep" => (
            "grep",
            clip(
                &redact(&one_line(
                    input.get("pattern").and_then(Value::as_str).unwrap_or(""),
                )),
                40,
            ),
            desc,
        ),
        "Glob" => (
            "glob",
            clip(
                &one_line(input.get("pattern").and_then(Value::as_str).unwrap_or("")),
                40,
            ),
            desc,
        ),
        "Bash" => {
            let cmd = input.get("command").and_then(Value::as_str).unwrap_or("");
            let label = if !desc.is_empty() {
                desc.clone()
            } else {
                clip(&redact(&one_line(cmd)), 48)
            };
            ("bash", label, desc)
        }
        "WebSearch" => (
            "web",
            clip(
                &redact(&one_line(
                    input.get("query").and_then(Value::as_str).unwrap_or(""),
                )),
                48,
            ),
            desc,
        ),
        "WebFetch" => (
            "fetch",
            clip(
                &redact(input.get("url").and_then(Value::as_str).unwrap_or("web")),
                48,
            ),
            desc,
        ),
        "Agent" | "Task" => (
            "agent",
            input
                .get("subagent_type")
                .and_then(Value::as_str)
                .unwrap_or("agent")
                .to_owned(),
            desc,
        ),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" => ("plan", "todos".to_owned(), desc),
        "EnterPlanMode" | "ExitPlanMode" => ("plan", "plan".to_owned(), desc),
        "AskUserQuestion" => ("ask", "question".to_owned(), desc),
        "Skill" => (
            "skill",
            clip(
                &one_line(
                    input
                        .get("skill")
                        .or_else(|| input.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("skill"),
                ),
                32,
            ),
            desc,
        ),
        _ if name.starts_with("mcp__") => {
            let parts: Vec<&str> = name.split("__").collect();
            let lbl = if parts.len() >= 3 {
                format!("{} · {}", parts[1], parts[2..].join("__"))
            } else {
                name.to_owned()
            };
            ("mcp", clip(&lbl, 40), desc)
        }
        _ => ("other", name.to_owned(), desc),
    }
}

impl SessionScanState {
    fn to_delta(&self, sid: &str) -> TranscriptDelta {
        let mut active: Vec<SubagentDelta> = self.active_subagents.values().cloned().collect();
        active.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id)));
        TranscriptDelta {
            session_id: sid.to_owned(),
            transcript_path: self.transcript_path.clone(),
            todos: self.todos.clone(),
            has_todos: self.has_todos,
            ctx_tokens: self.ctx_tokens,
            ctx_max: self.ctx_max,
            ctx_pct: self.ctx_pct,
            cache_read_tokens: self.cache_read_tokens,
            cache_creation_tokens: self.cache_creation_tokens,
            cache_ttl: self.cache_ttl.clone(),
            cache_until_ms: self.cache_until_ms,
            model: self.model.clone(),
            git_branch: self.git_branch.clone(),
            active_subagents: active,
            finished_subagents: self.finished_subagents.iter().cloned().collect(),
            last_reply: self.last_reply.clone(),
            title: self.title.clone(),
        }
    }

    fn apply_todos_from_tool(&mut self, name: &str, input: &Value) {
        if name == "TodoWrite"
            && let Some(arr) = input.get("todos").and_then(Value::as_array)
        {
            self.todos = arr
                .iter()
                .take(MAX_TODOS)
                .filter_map(|t| {
                    let raw = t
                        .get("content")
                        .or_else(|| t.get("activeForm"))
                        .or_else(|| t.get("text"))
                        .and_then(Value::as_str)?;
                    let content = clip(&redact(&one_line(raw)), 140);
                    if content.is_empty() {
                        return None;
                    }
                    Some(TodoItem {
                        content,
                        status: normalize_todo_status(t.get("status").and_then(Value::as_str)),
                    })
                })
                .collect();
            self.has_todos = true;
        } else if name == "TaskCreate"
            && let Some(subj) = input.get("subject").and_then(Value::as_str)
        {
            self.next_task_seq += 1;
            let content = clip(&redact(&one_line(subj)), 140);
            if !content.is_empty() {
                self.tasks.push(TrackedTask {
                    id: self.next_task_seq.to_string(),
                    content,
                    status: "todo".to_owned(),
                });
                self.sync_tasks_to_todos();
            }
        } else if name == "TaskUpdate"
            && let Some(tid) = input.get("taskId").and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
        {
            let status_raw = input.get("status").and_then(Value::as_str);
            if status_raw == Some("deleted") {
                self.tasks.retain(|t| t.id != tid);
            } else if let Some(task) = self.tasks.iter_mut().find(|t| t.id == tid) {
                if let Some(st) = status_raw {
                    task.status = normalize_todo_status(Some(st));
                }
                if let Some(subj) = input.get("subject").and_then(Value::as_str) {
                    let clean = clip(&redact(&one_line(subj)), 140);
                    if !clean.is_empty() {
                        task.content = clean;
                    }
                }
            }
            self.sync_tasks_to_todos();
        }
    }

    fn sync_tasks_to_todos(&mut self) {
        let start = self.tasks.len().saturating_sub(MAX_TODOS);
        self.todos = self.tasks[start..]
            .iter()
            .map(|t| TodoItem {
                content: t.content.clone(),
                status: t.status.clone(),
            })
            .collect();
        self.has_todos = true;
    }

    fn finish_subagent(&mut self, id: &str, ended_at: u64) {
        if let Some(mut sub) = self.active_subagents.remove(id) {
            sub.ended_at = Some(ended_at);
            self.finished_subagents.push_front(sub);
            while self.finished_subagents.len() > MAX_DONE_SUBAGENTS {
                self.finished_subagents.pop_back();
            }
        }
    }
}

fn read_subagent_meta(subagents_dir: &Path, agent_id: &str) -> (Option<String>, Option<String>) {
    if !is_valid_id(agent_id) {
        return (None, None);
    }
    let path = subagents_dir.join(format!("agent-{agent_id}.meta.json"));
    let Ok(text) = std::fs::read_to_string(path) else {
        return (None, None);
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return (None, None);
    };
    let kind = v
        .get("agentType")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let desc = v
        .get("description")
        .and_then(Value::as_str)
        .map(|d| clip(&redact(&one_line(d)), 70))
        .filter(|s| !s.is_empty());
    (kind, desc)
}

impl TranscriptScanner {
    pub fn new() -> Self {
        Self::default()
    }

    fn read_complete_lines(&mut self, path: &Path) -> Option<(Vec<String>, bool)> {
        let meta = std::fs::metadata(path).ok()?;
        let size = meta.len();
        if !self.files.contains_key(path) {
            self.files.insert(path.to_path_buf(), FileCursor::default());
            self.order.push_back(path.to_path_buf());
            while self.files.len() > MAX_TRACKED_FILES {
                if let Some(old) = self.order.pop_front() {
                    self.files.remove(&old);
                }
            }
        }
        let cur = self.files.get_mut(path)?;
        let mut reset = false;
        if size < cur.offset {
            cur.offset = 0;
            cur.len = size;
            reset = true;
        }
        if size == cur.offset {
            return None;
        }
        cur.len = size;
        let mut f = File::open(path).ok()?;
        f.seek(SeekFrom::Start(cur.offset)).ok()?;
        let to_read = (size - cur.offset).min(CHUNK_BYTES as u64) as usize;
        let mut buf = vec![0u8; to_read];
        let n = f.read(&mut buf).ok()?;
        buf.truncate(n);
        let Some(end) = buf.iter().rposition(|&b| b == b'\n') else {
            return None;
        };
        cur.offset += (end + 1) as u64;
        let text = String::from_utf8_lossy(&buf[..end]);
        let lines = text
            .split('\n')
            .map(|l| l.trim_end_matches('\r').to_owned())
            .collect();
        Some((lines, reset))
    }

    pub fn poll_once(&mut self, claude_projects_dir: &Path) -> Vec<TranscriptDelta> {
        let Ok(proj_entries) = std::fs::read_dir(claude_projects_dir) else {
            return Vec::new();
        };
        let mut main_files: Vec<(String, PathBuf)> = Vec::new();
        let mut sub_files: Vec<(String, String, PathBuf, PathBuf)> = Vec::new();

        for proj in proj_entries.flatten().take(200) {
            let proj_path = proj.path();
            if !proj_path.is_dir() {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&proj_path) else {
                continue;
            };
            for entry in entries.flatten().take(500) {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                        && is_valid_id(stem)
                        && !stem.starts_with("agent-")
                    {
                        main_files.push((stem.to_owned(), p));
                    }
                } else if p.is_dir()
                    && let Some(sid) = p.file_name().and_then(|s| s.to_str())
                    && is_valid_id(sid)
                {
                    let sub_dir = p.join("subagents");
                    if sub_dir.is_dir()
                        && let Ok(sub_entries) = std::fs::read_dir(&sub_dir)
                    {
                        for sub in sub_entries.flatten().take(128) {
                            let sp = sub.path();
                            if sp.is_file()
                                && sp.extension().and_then(|e| e.to_str()) == Some("jsonl")
                                && let Some(stem) = sp.file_stem().and_then(|s| s.to_str())
                                && let Some(agent_id) = stem.strip_prefix("agent-")
                                && is_valid_id(agent_id)
                            {
                                sub_files.push((
                                    sid.to_owned(),
                                    agent_id.to_owned(),
                                    sub_dir.clone(),
                                    sp,
                                ));
                            }
                        }
                    }
                }
            }
        }

        main_files.sort_by(|a, b| a.1.cmp(&b.1));
        sub_files.sort_by(|a, b| a.3.cmp(&b.3));

        let mut dirty_sids: Vec<String> = Vec::new();
        let now = now_ms();

        for (sid, path) in main_files {
            let Some((lines, reset)) = self.read_complete_lines(&path) else {
                continue;
            };
            let st = self.sessions.entry(sid.clone()).or_default();
            if reset {
                *st = SessionScanState::default();
            }
            st.transcript_path = path;
            for line in lines {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(rec) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if let Some(branch) = rec
                    .get("gitBranch")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    st.git_branch = Some(branch.to_owned());
                }
                if let Some(ct) = rec.get("customTitle").and_then(Value::as_str) {
                    st.custom_title = Some(ct.to_owned());
                }
                if let Some(ai) = rec.get("aiTitle").and_then(Value::as_str) {
                    st.ai_title = Some(ai.to_owned());
                }
                let best_title = st
                    .custom_title
                    .as_deref()
                    .or(st.ai_title.as_deref())
                    .unwrap_or("");
                if !best_title.is_empty() {
                    st.title = Some(clip(&redact(&one_line(best_title)), 80));
                }

                let rec_ts = parse_record_ts(&rec);
                let effective_ts = if rec_ts > 0 { rec_ts } else { now };

                let rtype = rec.get("type").and_then(Value::as_str).unwrap_or("");
                if rtype == "assistant" {
                    let msg = rec.get("message");
                    if let Some(model) = msg
                        .and_then(|m| m.get("model"))
                        .and_then(Value::as_str)
                        .filter(|m| !m.is_empty() && *m != "<synthetic>")
                    {
                        st.model = Some(model.to_owned());
                    }
                    if let Some(usage) = rec.get("usage").or_else(|| msg.and_then(|m| m.get("usage")))
                    {
                        let inp = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                        let cr = usage
                            .get("cache_read_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let cc_obj = usage.get("cache_creation");
                        let w1 = cc_obj
                            .and_then(|c| c.get("ephemeral_1h_input_tokens"))
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let cw = usage
                            .get("cache_creation_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let out = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                        let total_ctx = inp.saturating_add(cr).saturating_add(cw).saturating_add(out);
                        if total_ctx > 0 {
                            let is_1m = st
                                .model
                                .as_deref()
                                .is_some_and(|m| m.to_ascii_lowercase().contains("[1m]"))
                                || total_ctx > 200_000;
                            let max_ctx = if is_1m { 1_000_000 } else { 200_000 };
                            st.ctx_tokens = Some(total_ctx);
                            st.ctx_max = Some(max_ctx);
                            st.ctx_pct = Some((total_ctx as f32 / max_ctx as f32).clamp(0.0, 1.0));
                        }
                        if cr > 0 || cw > 0 || w1 > 0 {
                            let ttl = if w1 > 0 { "1h" } else { "5m" };
                            st.cache_read_tokens = cr;
                            st.cache_creation_tokens = cw.max(w1);
                            st.cache_ttl = Some(ttl_of(Some(ttl)).to_owned());
                            st.cache_until_ms = Some(effective_ts.saturating_add(ttl_ms(ttl)));
                        }
                    }

                    if let Some(blocks) = msg
                        .and_then(|m| m.get("content"))
                        .and_then(Value::as_array)
                    {
                        let mut text_parts: Vec<&str> = Vec::new();
                        for b in blocks {
                            match b.get("type").and_then(Value::as_str).unwrap_or("") {
                                "text" => {
                                    if let Some(t) = b.get("text").and_then(Value::as_str)
                                        && !t.trim().is_empty()
                                    {
                                        text_parts.push(t.trim());
                                    }
                                }
                                "tool_use" => {
                                    let tname = b.get("name").and_then(Value::as_str).unwrap_or("");
                                    let input = b.get("input").unwrap_or(&Value::Null);
                                    st.apply_todos_from_tool(tname, input);
                                    if matches!(tname, "Agent" | "Task") {
                                        let id = b
                                            .get("id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("sub")
                                            .to_owned();
                                        let kind = input
                                            .get("subagent_type")
                                            .and_then(Value::as_str)
                                            .unwrap_or("agent")
                                            .to_owned();
                                        let desc = clip(
                                            &redact(&one_line(
                                                input
                                                    .get("description")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or(""),
                                            )),
                                            70,
                                        );
                                        st.active_subagents.insert(
                                            id.clone(),
                                            SubagentDelta {
                                                id,
                                                kind,
                                                desc,
                                                model: None,
                                                started_at: effective_ts,
                                                seen_at: effective_ts,
                                                ended_at: None,
                                                steps: 0,
                                                last: None,
                                            },
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                        if !text_parts.is_empty() {
                            let joined = text_parts.join(" ");
                            st.last_reply = Some(clip(&redact(&one_line(&joined)), 240));
                        }
                    }
                } else if rtype == "user"
                    && let Some(blocks) = rec
                        .get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(Value::as_array)
                {
                    for b in blocks {
                        if b.get("type").and_then(Value::as_str) == Some("tool_result")
                            && let Some(tid) = b.get("tool_use_id").and_then(Value::as_str)
                        {
                            st.finish_subagent(tid, effective_ts);
                        }
                    }
                }
            }
            if !dirty_sids.contains(&sid) {
                dirty_sids.push(sid);
            }
        }

        for (sid, agent_id, sub_dir, sub_path) in sub_files {
            let Some((lines, _reset)) = self.read_complete_lines(&sub_path) else {
                continue;
            };
            let (meta_kind, meta_desc) = read_subagent_meta(&sub_dir, &agent_id);
            let st = self.sessions.entry(sid.clone()).or_default();
            if st.finished_subagents.iter().any(|s| s.id == agent_id) {
                continue;
            }
            let entry = st
                .active_subagents
                .entry(agent_id.clone())
                .or_insert_with(|| SubagentDelta {
                    id: agent_id.clone(),
                    kind: meta_kind.clone().unwrap_or_else(|| "agent".to_owned()),
                    desc: meta_desc.clone().unwrap_or_default(),
                    model: None,
                    started_at: now,
                    seen_at: now,
                    ended_at: None,
                    steps: 0,
                    last: None,
                });
            if let Some(k) = meta_kind {
                entry.kind = k;
            }
            if let Some(d) = meta_desc
                && entry.desc.is_empty()
            {
                entry.desc = d;
            }
            let mut finished = false;
            for line in lines {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(rec) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                let rec_ts = parse_record_ts(&rec);
                entry.seen_at = if rec_ts > 0 { rec_ts } else { now };
                if rec.get("type").and_then(Value::as_str) == Some("assistant") {
                    let msg = rec.get("message");
                    if let Some(m) = msg
                        .and_then(|x| x.get("model"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty() && *s != "<synthetic>")
                    {
                        entry.model = Some(m.to_owned());
                    }
                    let mut saw_tool = false;
                    if let Some(blocks) = msg
                        .and_then(|x| x.get("content"))
                        .and_then(Value::as_array)
                    {
                        for b in blocks {
                            if b.get("type").and_then(Value::as_str) == Some("tool_use") {
                                saw_tool = true;
                                entry.steps += 1;
                                let tname = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                                let input = b.get("input").unwrap_or(&Value::Null);
                                let (_k, lbl, _) = classify_block(tname, input);
                                entry.last = Some(if lbl.is_empty() {
                                    tname.to_owned()
                                } else {
                                    format!("{tname}: {lbl}")
                                });
                            }
                        }
                    }
                    if !saw_tool
                        && msg
                            .and_then(|x| x.get("stop_reason"))
                            .and_then(Value::as_str)
                            == Some("end_turn")
                    {
                        finished = true;
                    }
                }
            }
            if finished {
                let end_ts = entry.seen_at;
                st.finish_subagent(&agent_id, end_ts);
            }
            if !dirty_sids.contains(&sid) {
                dirty_sids.push(sid);
            }
        }

        dirty_sids
            .into_iter()
            .filter_map(|sid| self.sessions.get(&sid).map(|st| st.to_delta(&sid)))
            .collect()
    }
}

pub fn find_session_transcript(claude_projects_dir: &Path, sid: &str) -> Option<PathBuf> {
    if !is_valid_id(sid) {
        return None;
    }
    let rd = std::fs::read_dir(claude_projects_dir).ok()?;
    let fname = format!("{sid}.jsonl");
    for entry in rd.flatten().take(200) {
        let candidate = entry.path().join(&fname);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn summarize_image_block(b: &Value) -> Value {
    if let Some(src) = b.get("source") {
        let kind = src
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("base64");
        let media = src
            .get("media_type")
            .and_then(Value::as_str)
            .unwrap_or("image/png");
        let approx_bytes = src
            .get("data")
            .and_then(Value::as_str)
            .map(|d| (d.len() * 3) / 4)
            .unwrap_or(0);
        serde_json::json!({
            "kind": kind,
            "media_type": media,
            "bytes": approx_bytes,
        })
    } else if let Some(p) = b.get("path").and_then(Value::as_str) {
        serde_json::json!({
            "kind": "path",
            "path": redact(p),
        })
    } else {
        serde_json::json!({ "kind": "image" })
    }
}

fn extract_tool_result_text(b: &Value) -> String {
    let Some(content) = b.get("content") else {
        return String::new();
    };
    let raw = match content {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|part| {
                if part.get("type").and_then(Value::as_str) == Some("text") {
                    part.get("text").and_then(Value::as_str).map(str::to_owned)
                } else if part.get("type").and_then(Value::as_str) == Some("image") {
                    Some("[image]".to_owned())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    };
    clip(&redact(&strip_internal_tags(&raw).trim()), 4_000)
}

pub fn read_structured_log(
    claude_projects_dir: &Path,
    sid: &str,
    subagent_id: Option<&str>,
    tail: bool,
    limit: usize,
) -> Result<StructuredLogResponse> {
    let clean_sub = subagent_id.filter(|s| !s.is_empty());
    let Some(main_path) = find_session_transcript(claude_projects_dir, sid) else {
        return Ok(StructuredLogResponse {
            ok: true,
            items: Vec::new(),
            total_items: 0,
            truncated: false,
            subagent_id: clean_sub.map(str::to_owned),
        });
    };
    let target = if let Some(agent_id) = clean_sub {
        if !is_valid_id(agent_id) {
            return Ok(StructuredLogResponse {
                ok: true,
                items: Vec::new(),
                total_items: 0,
                truncated: false,
                subagent_id: Some(agent_id.to_owned()),
            });
        }
        main_path
            .parent()
            .unwrap_or(claude_projects_dir)
            .join(sid)
            .join("subagents")
            .join(format!("agent-{agent_id}.jsonl"))
    } else {
        main_path
    };
    read_structured_log_path(&target, clean_sub, tail, limit)
}

pub fn read_structured_log_path(
    file: &Path,
    subagent_id: Option<&str>,
    tail: bool,
    limit: usize,
) -> Result<StructuredLogResponse> {
    let clean_sub = subagent_id.filter(|s| !s.is_empty()).map(str::to_owned);
    let Ok(mut fh) = File::open(file) else {
        return Ok(StructuredLogResponse {
            ok: true,
            items: Vec::new(),
            total_items: 0,
            truncated: false,
            subagent_id: clean_sub,
        });
    };
    let size = fh.metadata()?.len();
    let len = size.min(LOG_TAIL_MAX_BYTES) as usize;
    if size > len as u64 {
        fh.seek(SeekFrom::Start(size - len as u64))?;
    }
    let mut buf = vec![0u8; len];
    fh.read_exact(&mut buf)?;
    let raw_text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = raw_text.split('\n').collect();
    if size > len as u64 && !lines.is_empty() {
        lines.remove(0);
    }

    let mut items: Vec<LogItem> = Vec::new();
    let mut tool_index_by_id: HashMap<String, usize> = HashMap::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(j) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let is_sidechain = j.get("isSidechain").and_then(Value::as_bool).unwrap_or(false);
        let is_meta = j.get("isMeta").and_then(Value::as_bool).unwrap_or(false);
        if (is_sidechain && clean_sub.is_none()) || is_meta {
            continue;
        }
        let ts = parse_record_ts(&j);
        let rtype = j.get("type").and_then(Value::as_str).unwrap_or("");
        let msg = j.get("message");
        let content = msg.and_then(|m| m.get("content"));

        if rtype == "user" {
            let mut texts: Vec<String> = Vec::new();
            let mut imgs: Vec<Value> = Vec::new();
            match content {
                Some(Value::String(s)) => texts.push(s.clone()),
                Some(Value::Array(arr)) => {
                    for b in arr {
                        match b.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text" => {
                                if let Some(t) = b.get("text").and_then(Value::as_str) {
                                    texts.push(t.to_owned());
                                }
                            }
                            "image" => imgs.push(summarize_image_block(b)),
                            "tool_result" => {
                                let res_txt = extract_tool_result_text(b);
                                let is_err = b
                                    .get("is_error")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                if let Some(tid) = b.get("tool_use_id").and_then(Value::as_str)
                                    && let Some(&idx) = tool_index_by_id.get(tid)
                                    && let Some(item) = items.get_mut(idx)
                                {
                                    if !res_txt.is_empty() {
                                        item.tool_result = Some(res_txt);
                                    }
                                    item.is_error = is_err;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            let joined = texts.join("\n");
            let stripped = strip_internal_tags(&joined);
            let clean = stripped.trim();
            if clean.is_empty() && imgs.is_empty() {
                if joined.contains("<agent-message") {
                    items.push(LogItem {
                        role: "note".to_owned(),
                        text: "Subagent report received".to_owned(),
                        ts,
                        kind: None,
                        tool_name: None,
                        desc: None,
                        tool_input: None,
                        tool_result: None,
                        is_error: false,
                        images: Vec::new(),
                        imgs: 0,
                        input_tokens: None,
                        output_tokens: None,
                        cache_read_tokens: None,
                        cost_usd: None,
                    });
                }
                continue;
            }
            let is_compact = j
                .get("isCompactSummary")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || clean.starts_with("This session is being continued from a previous conversation");
            if is_compact {
                items.push(LogItem {
                    role: "summary".to_owned(),
                    text: clip(&redact(clean), 12_000),
                    ts,
                    kind: None,
                    tool_name: None,
                    desc: None,
                    tool_input: None,
                    tool_result: None,
                    is_error: false,
                    images: Vec::new(),
                    imgs: 0,
                    input_tokens: None,
                    output_tokens: None,
                    cache_read_tokens: None,
                    cost_usd: None,
                });
                continue;
            }
            if clean.starts_with("[Request interrupted by user") {
                items.push(LogItem {
                    role: "note".to_owned(),
                    text: "Interrupted by user".to_owned(),
                    ts,
                    kind: None,
                    tool_name: None,
                    desc: None,
                    tool_input: None,
                    tool_result: None,
                    is_error: false,
                    images: Vec::new(),
                    imgs: 0,
                    input_tokens: None,
                    output_tokens: None,
                    cache_read_tokens: None,
                    cost_usd: None,
                });
                continue;
            }
            let img_count = imgs.len();
            items.push(LogItem {
                role: "user".to_owned(),
                text: clip(&redact(clean), 8_000),
                ts,
                kind: None,
                tool_name: None,
                desc: None,
                tool_input: None,
                tool_result: None,
                is_error: false,
                images: imgs,
                imgs: img_count,
                input_tokens: None,
                output_tokens: None,
                cache_read_tokens: None,
                cost_usd: None,
            });
        } else if rtype == "assistant"
            && let Some(Value::Array(blocks)) = content
        {
            let usage = j.get("usage").or_else(|| msg.and_then(|m| m.get("usage")));
            let model = msg
                .and_then(|m| m.get("model"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let inp = usage.and_then(|u| u.get("input_tokens")).and_then(Value::as_u64);
            let out = usage.and_then(|u| u.get("output_tokens")).and_then(Value::as_u64);
            let cr = usage
                .and_then(|u| u.get("cache_read_input_tokens"))
                .and_then(Value::as_u64);
            let cw = usage
                .and_then(|u| u.get("cache_creation_input_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let turn_cost = if let (Some(i), Some(o), Some((pi, po, pcr))) =
                (inp, out, price_of(model))
            {
                let c = ((i as f64) * pi
                    + (cw as f64) * pi * 1.25
                    + (cr.unwrap_or(0) as f64) * pcr
                    + (o as f64) * po)
                    / 1e6;
                Some((c * 10_000.0).round() / 10_000.0)
            } else {
                None
            };

            let start_idx = items.len();
            for b in blocks {
                match b.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text" => {
                        if let Some(txt) = b.get("text").and_then(Value::as_str)
                            && !txt.trim().is_empty()
                        {
                            items.push(LogItem {
                                role: "claude".to_owned(),
                                text: clip(&redact(txt.trim()), 12_000),
                                ts,
                                kind: None,
                                tool_name: None,
                                desc: None,
                                tool_input: None,
                                tool_result: None,
                                is_error: false,
                                images: Vec::new(),
                                imgs: 0,
                                input_tokens: None,
                                output_tokens: None,
                                cache_read_tokens: None,
                                cost_usd: None,
                            });
                        }
                    }
                    "image" => {
                        items.push(LogItem {
                            role: "claude".to_owned(),
                            text: "[image]".to_owned(),
                            ts,
                            kind: None,
                            tool_name: None,
                            desc: None,
                            tool_input: None,
                            tool_result: None,
                            is_error: false,
                            images: vec![summarize_image_block(b)],
                            imgs: 1,
                            input_tokens: None,
                            output_tokens: None,
                            cache_read_tokens: None,
                            cost_usd: None,
                        });
                    }
                    "tool_use" => {
                        let tname = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                        let raw_in = b.get("input").unwrap_or(&Value::Null);
                        let (kind, lbl, desc) = classify_block(tname, raw_in);
                        let text = if lbl.is_empty() {
                            tname.to_owned()
                        } else {
                            lbl
                        };
                        let idx = items.len();
                        items.push(LogItem {
                            role: "tool".to_owned(),
                            text,
                            ts,
                            kind: Some(kind.to_owned()),
                            tool_name: Some(tname.to_owned()),
                            desc: (!desc.is_empty()).then_some(desc),
                            tool_input: (!raw_in.is_null()).then(|| {
                                redact_and_clip_json_value(raw_in, TOOL_INPUT_WIRE_MAX_STR_CHARS)
                            }),
                            tool_result: None,
                            is_error: false,
                            images: Vec::new(),
                            imgs: 0,
                            input_tokens: None,
                            output_tokens: None,
                            cache_read_tokens: None,
                            cost_usd: None,
                        });
                        if let Some(tid) = b.get("id").and_then(Value::as_str) {
                            tool_index_by_id.insert(tid.to_owned(), idx);
                        }
                    }
                    _ => {}
                }
            }
            if items.len() > start_idx
                && let Some(last_item) = items.last_mut()
            {
                last_item.input_tokens = inp;
                last_item.output_tokens = out;
                last_item.cache_read_tokens = cr;
                last_item.cost_usd = turn_cost;
            }
        }
    }

    let total_items = items.len();
    let cap = limit.clamp(1, 500);
    let truncated = total_items > cap;
    let sliced = if truncated {
        if tail {
            items[total_items - cap..].to_vec()
        } else {
            items[..cap].to_vec()
        }
    } else {
        items
    };

    Ok(StructuredLogResponse {
        ok: true,
        items: sliced,
        total_items,
        truncated,
        subagent_id: clean_sub,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_handles_partial_eof_line_and_extracts_todos_ctx_and_subagents() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("d--repo");
        std::fs::create_dir_all(proj.join("sess1/subagents")).unwrap();
        let log = proj.join("sess1.jsonl");
        std::fs::write(
            &log,
            concat!(
                r#"{"type":"assistant","gitBranch":"feat/x","message":{"model":"claude-sonnet-4-5","usage":{"input_tokens":12000,"cache_read_input_tokens":48000,"output_tokens":600},"content":[{"type":"tool_use","name":"TodoWrite","input":{"todos":[{"content":"Fix bug","status":"in_progress"}]}}]}}"#,
                "\n",
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"half-written"#,
            ),
        )
        .unwrap();
        let mut scanner = TranscriptScanner::default();
        let deltas = scanner.poll_once(tmp.path());
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].todos[0].content, "Fix bug");
        assert_eq!(deltas[0].todos[0].status, "doing");
        assert_eq!(deltas[0].git_branch.as_deref(), Some("feat/x"));
        assert_eq!(deltas[0].ctx_tokens, Some(60_600));
        assert_eq!(deltas[0].cache_ttl.as_deref(), Some("5m"));

        // Append rest of split line; next poll reads it cleanly without duplicating line 1:
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        writeln!(f, "{}", r#" complete"}]}}"#).unwrap();
        let deltas2 = scanner.poll_once(tmp.path());
        assert_eq!(deltas2.len(), 1);
        assert_eq!(deltas2[0].last_reply.as_deref(), Some("half-written complete"));
    }

    #[test]
    fn scanner_resets_cursor_when_file_shrinks_and_tracks_subagent_lifecycle() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("d--repo");
        std::fs::create_dir_all(proj.join("s2/subagents")).unwrap();
        let main_log = proj.join("s2.jsonl");
        let sub_meta = proj.join("s2/subagents/agent-a1.meta.json");
        let sub_log = proj.join("s2/subagents/agent-a1.jsonl");

        std::fs::write(
            &main_log,
            concat!(
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Agent","input":{"subagent_type":"Explore","description":"Check API sk-ant-secret1234567890"}}],"usage":{"input_tokens":100,"output_tokens":20}}}"#,
                "\n"
            ),
        )
        .unwrap();
        std::fs::write(
            &sub_meta,
            r#"{"agentType":"Explore","description":"Inspect routes"}"#,
        )
        .unwrap();
        std::fs::write(
            &sub_log,
            concat!(
                r#"{"type":"assistant","message":{"model":"claude-haiku-4-5","content":[{"type":"tool_use","name":"Read","input":{"file_path":"src/lib.rs"}}]}}"#,
                "\n"
            ),
        )
        .unwrap();

        let mut scanner = TranscriptScanner::default();
        let d1 = scanner.poll_once(tmp.path());
        assert_eq!(d1.len(), 1);
        assert!(d1[0].active_subagents.iter().any(|s| s.id == "tu1" && !s.desc.contains("sk-ant-secret")));
        assert!(d1[0].active_subagents.iter().any(|s| s.id == "a1" && s.steps == 1 && s.model.as_deref() == Some("claude-haiku-4-5")));

        // Shrink main_log cleanly -> cursor resets to 0
        std::fs::write(
            &main_log,
            concat!(
                r#"{"type":"assistant","gitBranch":"main","message":{"content":[{"type":"text","text":"fresh"}]}}"#,
                "\n"
            ),
        )
        .unwrap();
        let d2 = scanner.poll_once(tmp.path());
        assert_eq!(d2.len(), 1);
        assert_eq!(d2[0].git_branch.as_deref(), Some("main"));
        assert_eq!(d2[0].last_reply.as_deref(), Some("fresh"));
    }

    #[test]
    fn structured_log_pairs_tool_inputs_results_images_summaries_and_per_turn_costs() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("d--repo");
        std::fs::create_dir_all(proj.join("s3/subagents")).unwrap();
        let log = proj.join("s3.jsonl");
        let sub_log = proj.join("s3/subagents/agent-sub9.jsonl");
        std::fs::write(
            &log,
            [
                r#"{"type":"user","timestamp":"2026-11-27T10:00:00Z","isCompactSummary":true,"message":{"content":"Summary with sk-ant-api03-ABCDEF1234567890"}}"#,
                r#"{"type":"user","timestamp":"2026-11-27T10:01:00Z","message":{"content":[{"type":"text","text":"Please inspect"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}}]}}"#,
                r#"{"type":"assistant","timestamp":"2026-11-27T10:01:02Z","message":{"model":"claude-sonnet-5-5","usage":{"input_tokens":100000,"output_tokens":10000,"cache_read_input_tokens":50000},"content":[{"type":"tool_use","id":"call_1","name":"Bash","input":{"command":"echo sk-secret123456","description":"Check echo"}},{"type":"text","text":"Working on it"}]}}"#,
                r#"{"type":"user","timestamp":"2026-11-27T10:01:03Z","message":{"content":[{"type":"tool_result","tool_use_id":"call_1","is_error":false,"content":"ok result"}]}}"#,
            ]
            .join("\n")
                + "\n",
        )
        .unwrap();
        std::fs::write(
            &sub_log,
            concat!(
                r#"{"type":"assistant","isSidechain":true,"message":{"model":"claude-haiku-4","content":[{"type":"text","text":"subagent text"}]}}"#,
                "\n"
            ),
        )
        .unwrap();

        let main = read_structured_log(tmp.path(), "s3", None, true, 50).unwrap();
        assert_eq!(main.total_items, 4);
        assert_eq!(main.items[0].role, "summary");
        assert!(!main.items[0].text.contains("sk-ant-api03"));
        assert_eq!(main.items[1].role, "user");
        assert_eq!(main.items[1].imgs, 1);
        assert_eq!(main.items[2].role, "tool");
        assert_eq!(main.items[2].tool_result.as_deref(), Some("ok result"));
        assert_eq!(main.items[3].role, "claude");
        assert_eq!(main.items[3].input_tokens, Some(100_000));
        assert!(main.items[3].cost_usd.unwrap_or(0.0) > 0.0);

        let sub = read_structured_log(tmp.path(), "s3", Some("sub9"), true, 50).unwrap();
        assert_eq!(sub.items.len(), 1);
        assert_eq!(sub.items[0].text, "subagent text");
    }
}
