use crate::redact::redact;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodexMessage {
    pub role: String,
    pub text: String,
}

fn extract_codex_text(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    if let Some(arr) = v.as_array() {
        let joined = arr
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .or_else(|| part.get("input_text"))
                    .or_else(|| part.get("output_text"))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        return (!joined.is_empty()).then_some(joined);
    }
    None
}

pub fn codex_home_dir() -> std::path::PathBuf {
    std::env::var("CODEX_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::config::home_dir().join(".codex"))
}

pub fn read_codex_history(transcript_path: &Path, max_items: usize) -> Vec<CodexMessage> {
    read_codex_history_inner(transcript_path, None, max_items)
}

pub fn read_codex_history_verified(
    transcript_path: &Path,
    allowed_root: &Path,
    expected_sid: Option<&str>,
    max_items: usize,
) -> Vec<CodexMessage> {
    let Ok(canon_root) = std::fs::canonicalize(allowed_root) else {
        return Vec::new();
    };
    let Ok(canon_file) = std::fs::canonicalize(transcript_path) else {
        return Vec::new();
    };
    if !canon_file.starts_with(&canon_root) || !canon_file.is_file() {
        return Vec::new();
    }
    read_codex_history_inner(&canon_file, expected_sid, max_items)
}

fn read_codex_history_inner(
    transcript_path: &Path,
    expected_sid: Option<&str>,
    max_items: usize,
) -> Vec<CodexMessage> {
    let Ok(text) = std::fs::read_to_string(transcript_path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut meta_sid: Option<String> = None;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "session_meta" {
            if let Some(id) = v
                .get("payload")
                .and_then(|p| p.get("id"))
                .and_then(Value::as_str)
            {
                meta_sid = Some(id.to_owned());
                if let Some(exp) = expected_sid
                    && id != exp
                {
                    return Vec::new();
                }
            }
            continue;
        }
        let payload = v.get("payload");
        let role = v
            .get("role")
            .or_else(|| payload.and_then(|p| p.get("role")))
            .and_then(Value::as_str);
        let msg = extract_codex_text(
            payload
                .and_then(|p| p.get("content"))
                .or_else(|| payload.and_then(|p| p.get("text")))
                .or_else(|| v.get("content"))
                .or_else(|| v.get("text")),
        );
        if let (Some(r), Some(m)) = (role, msg)
            && !m.trim().is_empty()
        {
            out.push(CodexMessage {
                role: r.to_owned(),
                text: redact(&m),
            });
        }
    }
    if let (Some(exp), Some(actual)) = (expected_sid, meta_sid.as_deref())
        && actual != exp
    {
        return Vec::new();
    }
    if out.len() > max_items {
        let drain = out.len() - max_items;
        out.drain(..drain);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_redacts_codex_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("t.jsonl");
        std::fs::write(&f, "{\"role\":\"user\",\"text\":\"run with sk-secret123456\"}\n").unwrap();
        let hist = read_codex_history(&f, 50);
        assert_eq!(hist.len(), 1);
        assert!(!hist[0].text.contains("sk-secret123456"));
    }

    #[test]
    fn parses_real_response_item_content_array() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("rollout-1.jsonl");
        let lines = [
            r#"{"type":"session_meta","payload":{"id":"codex-sid-1","cwd":"C:/repo"}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Fix login bug"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Updated auth.rs"}]}}"#,
        ]
        .join("\n");
        std::fs::write(&f, lines).unwrap();

        let hist = read_codex_history_verified(&f, dir.path(), Some("codex-sid-1"), 50);
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].role, "user");
        assert_eq!(hist[0].text, "Fix login bug");
        assert_eq!(hist[1].role, "assistant");
        assert_eq!(hist[1].text, "Updated auth.rs");
        assert!(
            read_codex_history_verified(&f, dir.path(), Some("wrong-sid"), 50).is_empty(),
            "mismatched session_meta.payload.id must be rejected"
        );
    }
}
