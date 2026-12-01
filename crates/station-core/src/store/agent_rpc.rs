use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot};

const MAX_RPC_FRAME_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcProtocolKind {
    CodexAppServer,
    Acp,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ApprovalReply {
    Allow,
    Deny,
    OptionId(String),
    Answers(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub enum RpcSessionEvent {
    Step {
        call_id: String,
        tool: String,
        input: Value,
    },
    StepDone {
        call_id: String,
        failed: bool,
    },
    MessageChunk {
        text: String,
    },
    TurnCompleted {
        status: String,
        error: Option<String>,
    },
    PermissionRequest {
        req_id: Value,
        method: String,
        tool: String,
        input: Value,
        options: Vec<(String, String)>,
    },
    Closed {
        error: Option<String>,
    },
}

#[derive(Debug, Clone)]
struct PendingServerApproval {
    method: String,
    options: Vec<(String, String)>,
}

struct RpcInner {
    pending_requests: HashMap<u64, oneshot::Sender<Result<Value>>>,
    pending_approvals: HashMap<String, PendingServerApproval>,
}

pub struct AgentRpcClient {
    kind: RpcProtocolKind,
    next_id: AtomicU64,
    closed: AtomicBool,
    out_tx: mpsc::Sender<Vec<u8>>,
    inner: Arc<Mutex<RpcInner>>,
    child: Mutex<Option<Child>>,
}

fn id_key(id: &Value) -> String {
    serde_json::to_string(id).unwrap_or_else(|_| id.to_string())
}

fn frame_outgoing(_kind: RpcProtocolKind, msg: &Value) -> Result<Vec<u8>> {
    // Both `codex app-server` (agent-rpc.mjs:19) and ACP (`agy --acp`, `opencode acp`)
    // use newline-delimited JSON-RPC (NDJSON) over stdio.
    let mut framed = serde_json::to_vec(msg)?;
    framed.push(b'\n');
    Ok(framed)
}

/// Encodes an ACP JSON-RPC sequence (`initialize` -> `session/new` -> `session/prompt`).
pub fn build_acp_prompt_sequence(cwd: &str, prompt: &str) -> String {
    let init = encode_rpc_request(
        1,
        "initialize",
        json!({
            "protocolVersion": 1,
            "clientInfo": { "name": "agents-station", "version": "0.1.0" },
        }),
    );
    let new_sess = encode_rpc_request(
        2,
        "session/new",
        json!({ "cwd": cwd, "mcpServers": [] }),
    );
    let turn = encode_rpc_request(
        3,
        "session/prompt",
        json!({ "cwd": cwd, "prompt": [{ "type": "text", "text": prompt }] }),
    );
    format!("{init}{new_sess}{turn}")
}

fn normalize_tool_label(kind: &str, title: &str) -> String {
    match kind {
        "execute" => "bash".to_owned(),
        "edit" => "edit".to_owned(),
        "read" => "read".to_owned(),
        "write" => "write".to_owned(),
        _ if !title.is_empty() => title.to_ascii_lowercase(),
        _ => "tool".to_owned(),
    }
}

fn build_approval_result(
    pending: Option<&PendingServerApproval>,
    decision: &ApprovalReply,
) -> Value {
    let method = pending.map(|p| p.method.as_str()).unwrap_or("");
    match method {
        "session/request_permission" => {
            let options = pending.map(|p| p.options.as_slice()).unwrap_or(&[]);
            match decision {
                ApprovalReply::Allow => {
                    if let Some((opt_id, _)) = options
                        .iter()
                        .find(|(_, k)| k == "allow_once" || k == "allow")
                    {
                        json!({ "outcome": { "outcome": "selected", "optionId": opt_id } })
                    } else {
                        json!({ "outcome": { "outcome": "cancelled" } })
                    }
                }
                ApprovalReply::Deny => {
                    if let Some((opt_id, _)) = options
                        .iter()
                        .find(|(_, k)| k == "reject_once" || k == "reject")
                    {
                        json!({ "outcome": { "outcome": "selected", "optionId": opt_id } })
                    } else {
                        json!({ "outcome": { "outcome": "cancelled" } })
                    }
                }
                ApprovalReply::OptionId(id) => {
                    json!({ "outcome": { "outcome": "selected", "optionId": id } })
                }
                ApprovalReply::Answers(v) => v.clone(),
            }
        }
        "item/tool/requestUserInput" => match decision {
            ApprovalReply::Answers(v) => json!({ "answers": v }),
            _ => json!({ "answers": {} }),
        },
        _ => match decision {
            ApprovalReply::Allow | ApprovalReply::OptionId(_) => json!({ "decision": "accept" }),
            ApprovalReply::Deny => json!({ "decision": "decline" }),
            ApprovalReply::Answers(v) => v.clone(),
        },
    }
}

async fn read_next_rpc_frame<R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
) -> Result<Option<Value>> {
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            return Ok(None);
        }
        if line.len() > MAX_RPC_FRAME_BYTES {
            anyhow::bail!("RPC frame exceeded {MAX_RPC_FRAME_BYTES} bytes");
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.len() >= 15 && trimmed[..15].eq_ignore_ascii_case("content-length:") {
            let len_str = trimmed[15..].trim();
            let content_len: usize = len_str
                .parse()
                .with_context(|| format!("invalid Content-Length header: {trimmed}"))?;
            if content_len > MAX_RPC_FRAME_BYTES {
                anyhow::bail!("RPC Content-Length {content_len} exceeded max");
            }
            // Drain headers up to empty line (\r\n or \n)
            loop {
                let mut hdr = String::new();
                let hn = reader.read_line(&mut hdr).await?;
                if hn == 0 {
                    return Ok(None);
                }
                if hdr.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0u8; content_len];
            reader.read_exact(&mut body).await?;
            let val: Value = serde_json::from_slice(&body)?;
            return Ok(Some(val));
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed)
            && val.is_object()
        {
            return Ok(Some(val));
        }
    }
}

async fn dispatch_incoming_message(
    msg: Value,
    inner: &Arc<Mutex<RpcInner>>,
    events_tx: &mpsc::Sender<RpcSessionEvent>,
    out_tx: &mpsc::Sender<Vec<u8>>,
    kind: RpcProtocolKind,
) {
    let method = msg.get("method").and_then(Value::as_str);
    let has_id = msg.get("id").is_some_and(|v| !v.is_null());

    if let (Some(m), true) = (method, has_id) {
        let req_id = msg["id"].clone();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let mapped = match m {
            "session/request_permission" => {
                let tc = params.get("toolCall").unwrap_or(&Value::Null);
                let kind_s = tc.get("kind").and_then(Value::as_str).unwrap_or("");
                let title_s = tc.get("title").and_then(Value::as_str).unwrap_or("");
                let input = tc.get("rawInput").cloned().unwrap_or(Value::Null);
                let options: Vec<(String, String)> = params
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|o| {
                                Some((
                                    o.get("optionId").and_then(Value::as_str)?.to_owned(),
                                    o.get("kind").and_then(Value::as_str).unwrap_or("").to_owned(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some((normalize_tool_label(kind_s, title_s), input, options))
            }
            "item/commandExecution/requestApproval" | "execCommandApproval" => {
                let (_, input) = crate::agent_events::normalize_tool("codex", "exec_command", params.clone());
                let cmd = input
                    .get("command")
                    .and_then(Value::as_str)
                    .filter(|command| !command.is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        params.get("parsedCmd").and_then(Value::as_array).map(|commands| {
                            commands.iter()
                                .filter_map(|command| ["cmd", "command"].iter().find_map(|key| command.get(*key).and_then(Value::as_str)))
                                .collect::<Vec<_>>()
                                .join("\n")
                        }).filter(|command| !command.is_empty())
                    })
                    .or_else(|| params.get("reason").and_then(Value::as_str).map(str::to_owned))
                    .unwrap_or_default();
                Some(("bash".to_owned(), json!({ "command": cmd }), Vec::new()))
            }
            "item/fileChange/requestApproval" | "applyPatchApproval" => {
                let fp = ["grantRoot", "file", "file_path", "path"]
                    .iter()
                    .find_map(|key| params.get(*key).and_then(Value::as_str))
                    .unwrap_or("");
                let mut input = params.as_object().cloned().unwrap_or_default();
                input.insert("file_path".to_owned(), json!(fp));
                Some(("edit".to_owned(), Value::Object(input), Vec::new()))
            }
            "item/tool/requestUserInput" => {
                let is_secret = params
                    .get("questions")
                    .and_then(Value::as_array)
                    .is_some_and(|qs| {
                        qs.iter()
                            .any(|q| q.get("isSecret").and_then(Value::as_bool) == Some(true))
                    });
                if is_secret {
                    if let Ok(bytes) = frame_outgoing(
                        kind,
                        &json!({ "jsonrpc": "2.0", "id": req_id, "result": { "answers": {} } }),
                    ) {
                        let _ = out_tx.send(bytes).await;
                    }
                    return;
                }
                Some(("ask".to_owned(), params.clone(), Vec::new()))
            }
            _ => None,
        };

        if let Some((tool, input, options)) = mapped {
            {
                let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
                g.pending_approvals.insert(
                    id_key(&req_id),
                    PendingServerApproval {
                        method: m.to_owned(),
                        options: options.clone(),
                    },
                );
            }
            let _ = events_tx
                .send(RpcSessionEvent::PermissionRequest {
                    req_id,
                    method: m.to_owned(),
                    tool,
                    input,
                    options,
                })
                .await;
        } else if let Ok(bytes) = frame_outgoing(
            kind,
            &json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": "Client method not supported" }
            }),
        ) {
            let _ = out_tx.send(bytes).await;
        }
        return;
    }

    if let Some(m) = method {
        let params = msg.get("params").unwrap_or(&Value::Null);
        match m {
            "session/update" => {
                let u = params.get("update").unwrap_or(&Value::Null);
                let kind_s = u
                    .get("sessionUpdate")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match kind_s {
                    "tool_call" => {
                        let call_id = u
                            .get("toolCallId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let tkind = u.get("kind").and_then(Value::as_str).unwrap_or("");
                        let title = u.get("title").and_then(Value::as_str).unwrap_or("");
                        let input = u.get("rawInput").cloned().unwrap_or(Value::Null);
                        let _ = events_tx
                            .send(RpcSessionEvent::Step {
                                call_id,
                                tool: normalize_tool_label(tkind, title),
                                input,
                            })
                            .await;
                    }
                    "tool_call_update" => {
                        let st = u.get("status").and_then(Value::as_str).unwrap_or("");
                        if st == "completed" || st == "failed" {
                            let call_id = u
                                .get("toolCallId")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let _ = events_tx
                                .send(RpcSessionEvent::StepDone {
                                    call_id,
                                    failed: st == "failed",
                                })
                                .await;
                        }
                    }
                    "agent_message_chunk" => {
                        if let Some(txt) = u
                            .get("content")
                            .filter(|c| c.get("type").and_then(Value::as_str) == Some("text"))
                            .and_then(|c| c.get("text"))
                            .and_then(Value::as_str)
                        {
                            let _ = events_tx
                                .send(RpcSessionEvent::MessageChunk {
                                    text: txt.to_owned(),
                                })
                                .await;
                        }
                    }
                    _ => {}
                }
            }
            "item/completed" => {
                let item = params.get("item").unwrap_or(&Value::Null);
                match item.get("type").and_then(Value::as_str).unwrap_or("") {
                    "agentMessage" => {
                        if let Some(txt) = item.get("text").and_then(Value::as_str) {
                            let _ = events_tx
                                .send(RpcSessionEvent::MessageChunk {
                                    text: txt.to_owned(),
                                })
                                .await;
                        }
                    }
                    "commandExecution" => {
                        let cid = item
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let cmd = item
                            .get("command")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let _ = events_tx
                            .send(RpcSessionEvent::Step {
                                call_id: cid.clone(),
                                tool: "bash".to_owned(),
                                input: json!({ "command": cmd }),
                            })
                            .await;
                        let exit_code = item.get("exitCode").and_then(Value::as_i64).unwrap_or(0);
                        let _ = events_tx
                            .send(RpcSessionEvent::StepDone {
                                call_id: cid,
                                failed: exit_code != 0,
                            })
                            .await;
                    }
                    _ => {}
                }
            }
            "turn/completed" => {
                let status = params
                    .get("turn")
                    .and_then(|t| t.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("completed")
                    .to_owned();
                let error = params
                    .get("turn")
                    .and_then(|t| t.get("error"))
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let _ = events_tx
                    .send(RpcSessionEvent::TurnCompleted { status, error })
                    .await;
            }
            _ => {}
        }
        return;
    }

    if let Some(id_val) = msg.get("id").and_then(Value::as_u64) {
        let tx = {
            let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
            g.pending_requests.remove(&id_val)
        };
        if let Some(tx) = tx {
            if let Some(err) = msg.get("error") {
                let err_msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Agent request failed");
                let _ = tx.send(Err(anyhow!("{err_msg}")));
            } else {
                let _ = tx.send(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
            }
        }
    }
}

impl AgentRpcClient {
    pub fn from_streams<W, R>(
        kind: RpcProtocolKind,
        writer: W,
        reader: R,
        events_tx: mpsc::Sender<RpcSessionEvent>,
    ) -> Self
    where
        W: AsyncWrite + Unpin + Send + 'static,
        R: AsyncRead + Unpin + Send + 'static,
    {
        Self::from_streams_with_child(kind, writer, reader, events_tx, None)
    }

    fn from_streams_with_child<W, R>(
        kind: RpcProtocolKind,
        mut writer: W,
        reader: R,
        events_tx: mpsc::Sender<RpcSessionEvent>,
        child: Option<Child>,
    ) -> Self
    where
        W: AsyncWrite + Unpin + Send + 'static,
        R: AsyncRead + Unpin + Send + 'static,
    {
        let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(128);
        let inner = Arc::new(Mutex::new(RpcInner {
            pending_requests: HashMap::new(),
            pending_approvals: HashMap::new(),
        }));

        tokio::spawn(async move {
            while let Some(bytes) = out_rx.recv().await {
                if writer.write_all(&bytes).await.is_err() || writer.flush().await.is_err() {
                    break;
                }
            }
        });

        let inner_r = Arc::clone(&inner);
        let tx_out_r = out_tx.clone();
        tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            let close_err = loop {
                match read_next_rpc_frame(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(msg, &inner_r, &events_tx, &tx_out_r, kind).await;
                    }
                    Ok(None) => break None,
                    Err(e) => break Some(e.to_string()),
                }
            };
            let waiters = {
                let mut g = inner_r.lock().unwrap_or_else(|e| e.into_inner());
                g.pending_approvals.clear();
                std::mem::take(&mut g.pending_requests)
            };
            let msg = close_err
                .clone()
                .unwrap_or_else(|| "Agent connection closed".to_owned());
            for (_, tx) in waiters {
                let _ = tx.send(Err(anyhow!("{msg}")));
            }
            let _ = events_tx
                .send(RpcSessionEvent::Closed { error: close_err })
                .await;
        });

        Self {
            kind,
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            out_tx,
            inner,
            child: Mutex::new(child),
        }
    }

    pub fn spawn(
        kind: RpcProtocolKind,
        cmd: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(String, String)],
        events_tx: mpsc::Sender<RpcSessionEvent>,
    ) -> Result<Self> {
        let mut command = tokio::process::Command::new(cmd);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (k, v) in env {
            command.env(k, v);
        }
        #[cfg(windows)]
        {
            use crate::state::git::CREATE_NO_WINDOW;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("spawning RPC child {}", cmd.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("missing child stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("missing child stdout"))?;
        Ok(Self::from_streams_with_child(
            kind,
            stdin,
            stdout,
            events_tx,
            Some(child),
        ))
    }

    pub async fn notify(&self, method: &str, params: Option<Value>) -> Result<()> {
        if self.closed.load(Ordering::Relaxed) {
            anyhow::bail!("Agent connection closed");
        }
        let payload = match params {
            Some(p) => json!({ "jsonrpc": "2.0", "method": method, "params": p }),
            None => json!({ "jsonrpc": "2.0", "method": method }),
        };
        let bytes = frame_outgoing(self.kind, &payload)?;
        self.out_tx
            .send(bytes)
            .await
            .map_err(|_| anyhow!("RPC writer closed"))
    }

    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
    ) -> Result<Value> {
        if self.closed.load(Ordering::Relaxed) {
            anyhow::bail!("Agent connection closed");
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.pending_requests.insert(id, tx);
        }
        let bytes = frame_outgoing(
            self.kind,
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )?;
        if self.out_tx.send(bytes).await.is_err() {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending_requests
                .remove(&id);
            anyhow::bail!("RPC writer closed");
        }
        match timeout {
            Some(dur) => match tokio::time::timeout(dur, rx).await {
                Ok(res) => res.map_err(|_| anyhow!("Agent connection closed"))?,
                Err(_) => {
                    self.inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pending_requests
                        .remove(&id);
                    anyhow::bail!("{method} timed out");
                }
            },
            None => rx.await.map_err(|_| anyhow!("Agent connection closed"))?,
        }
    }

    pub async fn respond_approval(&self, req_id: Value, decision: ApprovalReply) -> Result<()> {
        if self.closed.load(Ordering::Relaxed) {
            anyhow::bail!("Agent connection closed");
        }
        let pending = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.pending_approvals.remove(&id_key(&req_id))
        };
        let result = build_approval_result(pending.as_ref(), &decision);
        let bytes = frame_outgoing(
            self.kind,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": result }),
        )?;
        self.out_tx
            .send(bytes)
            .await
            .map_err(|_| anyhow!("RPC writer closed"))
    }

    pub async fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        let child_opt = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = child_opt {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    pub params: Value,
}

pub fn encode_rpc_request(id: u64, method: &str, params: Value) -> String {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    format!("{req}\n")
}

pub fn encode_rpc_notification(method: &str, params: Option<Value>) -> String {
    let note = match params {
        Some(p) => json!({ "jsonrpc": "2.0", "method": method, "params": p }),
        None => json!({ "jsonrpc": "2.0", "method": method }),
    };
    format!("{note}\n")
}

pub fn parse_rpc_line(line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if v.is_object() { Some(v) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn codex_approval_preserves_commands_and_all_changed_paths() {
        let inner = Arc::new(Mutex::new(RpcInner {
            pending_requests: HashMap::new(),
            pending_approvals: HashMap::new(),
        }));
        let (events_tx, mut events_rx) = mpsc::channel(1);
        let (out_tx, _out_rx) = mpsc::channel(1);
        for (method, params, expected) in [
            ("execCommandApproval", json!({ "command": ["rm", "-rf", "./cache"] }), "rm -rf ./cache"),
            ("execCommandApproval", json!({ "command": null, "parsedCmd": [{ "cmd": "git reset --hard" }] }), "git reset --hard"),
            ("item/commandExecution/requestApproval", json!({ "command": null, "reason": "rm -rf ./cache" }), "rm -rf ./cache"),
        ] {
            dispatch_incoming_message(
                json!({ "id": 1, "method": method, "params": params }),
                &inner, &events_tx, &out_tx, RpcProtocolKind::CodexAppServer,
            ).await;
            let RpcSessionEvent::PermissionRequest { input, .. } = events_rx.recv().await.unwrap() else {
                panic!("expected approval request");
            };
            assert_eq!(input["command"], expected, "{method}");
        }
        for params in [
            json!({ "grantRoot": null, "file": ".env" }),
            json!({ "grantRoot": "repo", "changes": { "a.rs": {}, "z/.env": {} } }),
            json!({ "grantRoot": null, "fileChanges": { "a.rs": { "type": "add", "content": "" }, "z/.env": { "type": "add", "content": "SECRET=value" } } }),
            json!({ "grantRoot": null, "fileChanges": { "src/safe.rs": { "type": "update", "unified_diff": "", "move_path": ".env" } } }),
            json!({ "grantRoot": "repo", "changes": { "src/safe.rs": { "type": "update", "unified_diff": "", "move_path": ".env" } } }),
        ] {
            dispatch_incoming_message(
                json!({ "id": 2, "method": "applyPatchApproval", "params": params }),
                &inner, &events_tx, &out_tx, RpcProtocolKind::CodexAppServer,
            ).await;
            let RpcSessionEvent::PermissionRequest { input, .. } = events_rx.recv().await.unwrap() else {
                panic!("expected file approval request");
            };
            if params.get("file").is_some() {
                assert_eq!(input["file_path"], ".env");
            }
            for key in ["changes", "fileChanges"] {
                assert_eq!(input.get(key), params.get(key));
            }
            let detail = input["file_path"].as_str().unwrap();
            assert_eq!(crate::shared::danger::tool_danger_key("edit", &input, detail), Some("sensitiveFile"));
        }
    }

    #[test]
    fn encodes_and_parses_jsonrpc_lines() {
        let s = encode_rpc_request(
            1,
            "initialize",
            json!({ "clientInfo": { "name": "agents-station" } }),
        );
        assert!(s.ends_with('\n'));
        let parsed = parse_rpc_line(&s).unwrap();
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["method"], "initialize");
    }

    async fn mock_acp_peer<W, R>(mut out: W, mut inp: R)
    where
        W: AsyncWrite + Unpin,
        R: AsyncRead + Unpin,
    {
        let note1 = json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "s1",
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tc1",
                    "title": "Run bash",
                    "kind": "execute",
                    "rawInput": { "command": "echo hi" }
                }
            }
        });
        out.write_all(format!("{note1}\n").as_bytes()).await.unwrap();
        let req = json!({
            "jsonrpc": "2.0",
            "id": 99,
            "method": "session/request_permission",
            "params": {
                "sessionId": "s1",
                "toolCall": { "kind": "execute", "title": "Bash", "rawInput": { "command": "echo hi" } },
                "options": [
                    { "optionId": "opt-allow", "kind": "allow_once" },
                    { "optionId": "opt-deny", "kind": "reject_once" }
                ]
            }
        });
        out.write_all(format!("{req}\n").as_bytes()).await.unwrap();
        out.flush().await.unwrap();
        let mut reader = BufReader::new(&mut inp);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        let reply: Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(reply["id"], 99);
        assert_eq!(reply["result"]["outcome"]["optionId"], "opt-allow");
    }

    #[tokio::test]
    async fn json_rpc_codec_streams_updates_and_bridges_server_permission_request() {
        let (client_in, server_out) = tokio::io::duplex(4096);
        let (server_in, client_out) = tokio::io::duplex(4096);
        let (tx, mut rx) = mpsc::channel(16);
        let rpc = AgentRpcClient::from_streams(RpcProtocolKind::Acp, client_out, client_in, tx);
        let peer = tokio::spawn(mock_acp_peer(server_out, server_in));
        let ev1 = rx.recv().await.unwrap();
        assert!(matches!(ev1, RpcSessionEvent::Step { .. }));
        let ev2 = rx.recv().await.unwrap();
        let RpcSessionEvent::PermissionRequest { req_id, tool, .. } = ev2 else {
            panic!("expected PermissionRequest, got {ev2:?}");
        };
        assert_eq!(tool, "bash");
        rpc.respond_approval(req_id, ApprovalReply::Allow)
            .await
            .unwrap();
        peer.await.unwrap();
    }

    #[tokio::test]
    async fn codex_app_server_uses_ndjson_framing_and_correlates_requests() {
        let (client_in, mut server_out) = tokio::io::duplex(4096);
        let (server_in, client_out) = tokio::io::duplex(4096);
        let (tx, mut rx) = mpsc::channel(16);
        let rpc = Arc::new(AgentRpcClient::from_streams(
            RpcProtocolKind::CodexAppServer,
            client_out,
            client_in,
            tx,
        ));

        let peer = tokio::spawn(async move {
            let mut reader = BufReader::new(server_in);
            let req = read_next_rpc_frame(&mut reader).await.unwrap().unwrap();
            assert_eq!(req["method"], "initialize");
            let resp = json!({ "jsonrpc": "2.0", "id": req["id"], "result": { "capabilities": {} } });
            let bytes = frame_outgoing(RpcProtocolKind::CodexAppServer, &resp).unwrap();
            server_out.write_all(&bytes).await.unwrap();

            let appr = json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "item/commandExecution/requestApproval",
                "params": { "command": "git status" }
            });
            server_out
                .write_all(&frame_outgoing(RpcProtocolKind::CodexAppServer, &appr).unwrap())
                .await
                .unwrap();
            server_out.flush().await.unwrap();

            let reply = read_next_rpc_frame(&mut reader).await.unwrap().unwrap();
            assert_eq!(reply["id"], 7);
            assert_eq!(reply["result"]["decision"], "decline");
        });

        let init_res = rpc
            .request("initialize", json!({}), Some(Duration::from_secs(2)))
            .await
            .unwrap();
        assert!(init_res.is_object());

        let ev = rx.recv().await.unwrap();
        let RpcSessionEvent::PermissionRequest { req_id, tool, .. } = ev else {
            panic!("expected permission request");
        };
        assert_eq!(tool, "bash");
        rpc.respond_approval(req_id, ApprovalReply::Deny)
            .await
            .unwrap();
        peer.await.unwrap();
    }

    #[tokio::test]
    async fn codex_uses_ndjson_and_acp_calls_session_new_before_prompt() {
        let framed = frame_outgoing(
            RpcProtocolKind::CodexAppServer,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        )
        .unwrap();
        let s = String::from_utf8(framed).unwrap();
        assert!(
            !s.starts_with("Content-Length:"),
            "Codex app-server must use NDJSON framing, not Content-Length"
        );
        assert!(s.ends_with('\n'));

        let acp_payload = build_acp_prompt_sequence("C:/repo", "check tests");
        let new_pos = acp_payload
            .find("\"method\":\"session/new\"")
            .expect("ACP must call session/new");
        let prompt_pos = acp_payload
            .find("\"method\":\"session/prompt\"")
            .expect("ACP must call session/prompt");
        assert!(new_pos < prompt_pos, "session/new must precede session/prompt");
    }
}
