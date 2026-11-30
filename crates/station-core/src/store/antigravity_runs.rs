use crate::redact::redact;
use crate::store::codex_history::CodexMessage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntigravityRun {
    pub id: String,
    pub path: PathBuf,
    pub modified_ms: u64,
    #[serde(default)]
    pub from_conversations_db: bool,
}

pub struct AntigravityWatcher {
    brain_dir: PathBuf,
    seen: HashMap<String, u64>,
}

fn is_safe_conv_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl AntigravityWatcher {
    pub fn new(brain_dir: PathBuf) -> Self {
        Self {
            brain_dir,
            seen: HashMap::new(),
        }
    }

    fn conversation_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if let Some(ag_root) = self.brain_dir.parent() {
            dirs.push(ag_root.join("conversations"));
            if let Some(gemini_root) = ag_root.parent() {
                let ide_conv = gemini_root.join("antigravity-ide").join("conversations");
                if !dirs.contains(&ide_conv) {
                    dirs.push(ide_conv);
                }
            }
        }
        dirs
    }

    pub fn peek_runs(&self) -> Vec<AntigravityRun> {
        self.collect_runs_inner()
            .into_iter()
            .map(|(_, run)| run)
            .collect()
    }

    pub fn scan_changed(&mut self) -> Vec<AntigravityRun> {
        let items = self.collect_runs_inner();
        let mut changed = Vec::with_capacity(items.len());
        for (key, run) in items {
            self.seen.insert(key, run.modified_ms);
            changed.push(run);
        }
        changed
    }

    fn collect_runs_inner(&self) -> Vec<(String, AntigravityRun)> {
        let mut items = Vec::new();
        for conv_dir in self.conversation_dirs() {
            let Ok(entries) = std::fs::read_dir(&conv_dir) else {
                continue;
            };
            for e in entries.flatten().take(200) {
                let p = e.path();
                if !p.is_file() {
                    continue;
                }
                let is_db = p
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("db"));
                if !is_db {
                    continue;
                }
                let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !is_safe_conv_id(stem) {
                    continue;
                }
                let modified_ms = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let key = format!("db:{stem}");
                if self.seen.get(&key).copied() != Some(modified_ms) {
                    items.push((
                        key,
                        AntigravityRun {
                            id: stem.to_owned(),
                            path: p,
                            modified_ms,
                            from_conversations_db: true,
                        },
                    ));
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(&self.brain_dir) {
            for e in entries.flatten().take(200) {
                let p = e.path();
                if !p.is_dir() {
                    continue;
                }
                let id = e.file_name().to_string_lossy().into_owned();
                if !is_safe_conv_id(&id) {
                    continue;
                }
                let modified_ms = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let key = format!("brain:{id}");
                if self.seen.get(&key).copied() != Some(modified_ms) {
                    items.push((
                        key,
                        AntigravityRun {
                            id,
                            path: p,
                            modified_ms,
                            from_conversations_db: false,
                        },
                    ));
                }
            }
        }
        items
    }

    pub fn brain_dir(&self) -> &Path {
        &self.brain_dir
    }
}

/// Reads `.system_generated/logs/transcript.jsonl` from an Antigravity `brain/<id>` directory.
pub fn read_antigravity_transcript(
    brain_dir: &Path,
    sid: &str,
    max_items: usize,
) -> Vec<CodexMessage> {
    let clean_id = sid.strip_prefix("antigravity:").unwrap_or(sid);
    if !is_safe_conv_id(clean_id) {
        return Vec::new();
    }
    let transcript = brain_dir
        .join(clean_id)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    let Ok(text) = std::fs::read_to_string(&transcript) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let role = v
            .get("role")
            .or_else(|| v.get("message").and_then(|m| m.get("role")))
            .or_else(|| v.get("type"))
            .and_then(Value::as_str);
        let content_val = v
            .get("content")
            .or_else(|| v.get("text"))
            .or_else(|| v.get("message").and_then(|m| m.get("content")));
        let msg = match content_val {
            Some(Value::String(s)) => Some(s.trim().to_owned()),
            Some(Value::Array(arr)) => {
                let s = arr
                    .iter()
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                (!s.trim().is_empty()).then(|| s.trim().to_owned())
            }
            _ => None,
        };
        if let (Some(r), Some(m)) = (role, msg)
            && !m.is_empty()
        {
            out.push(CodexMessage {
                role: r.to_owned(),
                text: redact(&m),
            });
        }
    }
    if out.len() > max_items {
        let drain = out.len() - max_items;
        out.drain(..drain);
    }
    out
}

/// Reads an OpenCode session history JSONL/JSON file into redacted `CodexMessage` entries.
pub fn read_opencode_history(path: &Path, max_items: usize) -> Vec<CodexMessage> {
    crate::store::codex_history::read_codex_history(path, max_items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches_conversations_db_and_reads_brain_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let ag_root = dir.path().join("antigravity");
        let conv_dir = ag_root.join("conversations");
        let brain_dir = ag_root.join("brain");
        let log_dir = brain_dir.join("conv-42").join(".system_generated").join("logs");
        std::fs::create_dir_all(&conv_dir).unwrap();
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::write(conv_dir.join("conv-42.db"), b"sqlite-stub").unwrap();
        std::fs::write(
            log_dir.join("transcript.jsonl"),
            "{\"role\":\"user\",\"content\":\"Build 3D scene\"}\n{\"role\":\"assistant\",\"content\":\"Done building scene\"}\n",
        )
        .unwrap();

        let mut watcher = AntigravityWatcher::new(brain_dir.clone());
        let runs = watcher.scan_changed();
        assert!(
            runs.iter().any(|r| r.id == "conv-42" && r.from_conversations_db),
            "watcher must detect conversations/*.db runs: {runs:?}"
        );
        let items = read_antigravity_transcript(&brain_dir, "conv-42", 50);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].role, "user");
        assert_eq!(items[1].text, "Done building scene");
    }

    #[test]
    fn peek_runs_does_not_consume_scan_changed_deltas() {
        let dir = tempfile::tempdir().unwrap();
        let ag_root = dir.path().join("antigravity");
        let conv_dir = ag_root.join("conversations");
        let brain_dir = ag_root.join("brain");
        std::fs::create_dir_all(&conv_dir).unwrap();
        std::fs::create_dir_all(&brain_dir).unwrap();
        std::fs::write(conv_dir.join("conv-99.db"), b"sqlite-stub").unwrap();

        let mut watcher = AntigravityWatcher::new(brain_dir);
        let peeked = watcher.peek_runs();
        assert_eq!(peeked.len(), 1);
        let delta = watcher.scan_changed();
        assert_eq!(delta.len(), 1);
        assert_eq!(delta[0].id, "conv-99");
        assert!(watcher.scan_changed().is_empty());
    }
}
