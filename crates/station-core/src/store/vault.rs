use crate::atomic::{write_bytes_atomic, write_json_atomic};
use crate::redact::{redact, redact_json_value};
use crate::state::sessions::now_ms;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;
use unicode_normalization::UnicodeNormalization;

const MAX_TEXT: usize = 20_000;
const MAX_MSGS: usize = 4_000;
const MAX_RAW_JSONL_BYTES: u64 = 64 * 1024 * 1024;
// Unlimited archive retention: vault entries are never evicted.
#[cfg(test)]
const MAX_VAULT_ENTRIES: usize = 500;
const ARCHIVE_VERSION: u32 = 2;

const WRAP_TAGS: &[&str] = &[
    "system-reminder",
    "ide_opened_file",
    "ide_selection",
    "command-name",
    "command-message",
    "command-args",
    "local-command-stdout",
    "local-command-stderr",
    "local-command-caveat",
];

fn is_zero(n: &usize) -> bool {
    *n == 0
}

pub fn is_valid_sid(sid: &str) -> bool {
    !sid.is_empty()
        && sid.len() <= 120
        && !sid.contains("..")
        && sid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b':')
}

/// Lowercase, accent-insensitive Vietnamese/Latin folding for search:
/// `"Tối ưu RAM"` -> `"toi uu ram"`, `"đ/Đ"` -> `"d"`.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.nfd() {
        match ch {
            '\u{0300}'..='\u{036f}' => {}
            'đ' | 'Đ' => out.push('d'),
            other => {
                for lower in other.to_lowercase() {
                    out.push(lower);
                }
            }
        }
    }
    out
}

/// Strips `<system-reminder>` and editor/command wrapper tags plus `<pasted_content>` markers.
pub fn clean_prompt(text: &str) -> String {
    static WRAP_RES: OnceLock<Vec<Regex>> = OnceLock::new();
    static PASTED_RE: OnceLock<Regex> = OnceLock::new();

    let wrap_res = WRAP_RES.get_or_init(|| {
        WRAP_TAGS
            .iter()
            .map(|tag| Regex::new(&format!(r"(?s)<{tag}>.*?</{tag}>")).unwrap())
            .collect()
    });
    let pasted_re = PASTED_RE.get_or_init(|| Regex::new(r"</?pasted_content[^>]*>").unwrap());

    let mut cur = text.to_owned();
    for re in wrap_res {
        cur = re.replace_all(&cur, "").into_owned();
    }
    pasted_re.replace_all(&cur, "").trim().to_owned()
}

fn clip_chars(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn parse_iso_ms(raw: Option<&str>) -> u64 {
    let Some(s) = raw else {
        return 0;
    };
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp_millis().max(0) as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultMessage {
    pub r: String,
    pub t: String,
    pub at: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ph: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedTranscript {
    pub v: u32,
    pub sid: String,
    pub title: String,
    pub cwd: String,
    pub start: u64,
    pub end: u64,
    pub msgs: Vec<VaultMessage>,
    pub gone: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultPrompt {
    pub t: String,
    pub ph: usize,
    pub at: u64,
    pub sid: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEntry {
    pub sid: String,
    pub agent: String,
    pub title: String,
    pub cwd: String,
    pub updated_at: u64,
    pub prompts: Vec<VaultPrompt>,
    #[serde(default)]
    pub start: u64,
    #[serde(default)]
    pub end: u64,
    #[serde(default)]
    pub n: usize,
    #[serde(default)]
    pub first: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub mtime: u64,
    #[serde(default)]
    pub gone: u64,
    #[serde(default)]
    pub bytes: usize,
    #[serde(default)]
    pub scanned: bool,
}

#[derive(Debug, Clone)]
pub struct VaultSearchHit<'a> {
    pub entry: &'a VaultEntry,
    pub snip: Option<String>,
    pub snip_by: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct VaultFile {
    entries: HashMap<String, VaultEntry>,
}

struct ParsedTranscript {
    title: String,
    cwd: String,
    start: u64,
    end: u64,
    msgs: Vec<VaultMessage>,
}

fn parse_transcript_jsonl(text: &str) -> ParsedTranscript {
    let mut out = ParsedTranscript {
        title: String::new(),
        cwd: String::new(),
        start: 0,
        end: 0,
        msgs: Vec::new(),
    };
    let mut custom_title: Option<String> = None;
    let mut ai_title: Option<String> = None;

    for line in text.lines() {
        if !line.contains("\"type\":\"user\"")
            && !line.contains("\"type\": \"user\"")
            && !line.contains("\"type\":\"assistant\"")
            && !line.contains("\"type\": \"assistant\"")
            && !line.contains("-title\"")
        {
            continue;
        }
        let Ok(j) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = j.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "custom-title" {
            if let Some(t) = j.get("customTitle").and_then(Value::as_str) {
                custom_title = Some(t.to_owned());
            }
            continue;
        }
        if kind == "ai-title" {
            if let Some(t) = j.get("aiTitle").and_then(Value::as_str) {
                ai_title = Some(t.to_owned());
            }
            continue;
        }
        if j.get("isSidechain").and_then(Value::as_bool) == Some(true)
            || j.get("isMeta").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        if out.cwd.is_empty()
            && let Some(cwd) = j.get("cwd").and_then(Value::as_str)
        {
            out.cwd = cwd.to_owned();
        }
        let at = parse_iso_ms(j.get("timestamp").and_then(Value::as_str));
        let content = j.get("message").and_then(|m| m.get("content"));

        let (role, raw_text, ph) = match kind {
            "user" => {
                let raw = match content {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(arr)) => arr
                        .iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                        .filter_map(|b| b.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                let cleaned = clean_prompt(&raw);
                let text = if cleaned.starts_with("[Request interrupted") {
                    String::new()
                } else {
                    cleaned
                };
                let photos = content
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter(|b| b.get("type").and_then(Value::as_str) == Some("image"))
                            .count()
                    })
                    .unwrap_or(0);
                ("u", text, photos)
            }
            "assistant" => {
                let text = match content {
                    Some(Value::String(s)) => s.trim().to_owned(),
                    Some(Value::Array(arr)) => arr
                        .iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                        .filter_map(|b| b.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n")
                        .trim()
                        .to_owned(),
                    _ => String::new(),
                };
                ("c", text, 0)
            }
            _ => continue,
        };

        if raw_text.is_empty() {
            continue;
        }
        let safe_text = clip_chars(&redact(&raw_text), MAX_TEXT);
        if at > 0 {
            if out.start == 0 {
                out.start = at;
            }
            out.end = out.end.max(at);
        }
        if out.msgs.len() < MAX_MSGS {
            out.msgs.push(VaultMessage {
                r: role.to_owned(),
                t: safe_text,
                at,
                ph,
            });
        }
    }

    let raw_title = custom_title.or(ai_title).unwrap_or_default();
    out.title = redact(raw_title.trim());
    out
}

fn redact_jsonl_lines(raw_text: &str) -> String {
    let mut out = String::with_capacity(raw_text.len());
    for line in raw_text.lines() {
        if let Ok(val) = serde_json::from_str::<Value>(line) {
            let clean = redact_json_value(&val);
            if let Ok(serialized) = serde_json::to_string(&clean) {
                out.push_str(&serialized);
            } else {
                out.push_str(&redact(line));
            }
        } else {
            out.push_str(&redact(line));
        }
        out.push('\n');
    }
    out
}

fn read_gzip_bounded(path: &Path, max_bytes: u64) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = GzDecoder::new(file).take(max_bytes.saturating_add(1));
    let mut buf = Vec::new();
    decoder.read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > max_bytes {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn collect_jsonl_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            collect_jsonl_files(&path, out, depth + 1);
        } else if ft.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("jsonl")
        {
            out.push(path);
        }
    }
}

pub struct VaultStore {
    file: PathBuf,
    archive_dir: PathBuf,
    data: VaultFile,
    scanned_at: u64,
}

impl VaultStore {
    pub fn load(data_dir: &Path) -> Self {
        let file = data_dir.join("vault.json");
        let archive_dir = data_dir.join("vault").join("c");
        let data = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| serde_json::from_str::<VaultFile>(&s).ok())
            .unwrap_or_default();
        Self {
            file,
            archive_dir,
            data,
            scanned_at: 0,
        }
    }

    pub fn scanned_at(&self) -> u64 {
        self.scanned_at
    }

    pub fn archive_path(&self, sid: &str) -> Option<PathBuf> {
        is_valid_sid(sid).then(|| {
            let safe_stem = sid.replace(':', "_");
            self.archive_dir.join(format!("{safe_stem}.jsonl.gz"))
        })
    }

    pub fn record_prompt(
        &mut self,
        sid: &str,
        agent: &str,
        title: &str,
        cwd: &str,
        text: &str,
        photos: usize,
        now_ms: u64,
    ) {
        let safe_text = redact(&clean_prompt(text));
        let safe_title = redact(title);
        let entry = self
            .data
            .entries
            .entry(sid.to_owned())
            .or_insert_with(|| VaultEntry {
                sid: sid.to_owned(),
                agent: agent.to_owned(),
                title: safe_title.clone(),
                cwd: cwd.to_owned(),
                updated_at: now_ms,
                prompts: Vec::new(),
                start: now_ms,
                end: now_ms,
                n: 0,
                first: String::new(),
                size: 0,
                mtime: 0,
                gone: 0,
                bytes: 0,
                scanned: false,
            });
        entry.updated_at = now_ms;
        entry.end = entry.end.max(now_ms);
        if entry.start == 0 {
            entry.start = now_ms;
        }
        if !safe_title.is_empty() {
            entry.title = safe_title;
        }
        if entry.first.is_empty() && !safe_text.is_empty() {
            entry.first = clip_chars(&safe_text, 300);
        }
        entry.prompts.push(VaultPrompt {
            t: safe_text,
            ph: photos,
            at: now_ms,
            sid: sid.to_owned(),
            title: entry.title.clone(),
        });
        entry.n = entry.n.max(entry.prompts.len());
        if entry.prompts.len() > 200 {
            let drain = entry.prompts.len() - 200;
            entry.prompts.drain(..drain);
        }
    }

    /// Scans `claude_dir/projects/**/*.jsonl`, strips `<system-reminder>` blocks,
    /// archives raw `.jsonl` transcripts as `.jsonl.gz` via `flate2`, and updates the index.
    pub fn scan_claude_projects(&mut self, claude_dir: &Path) -> usize {
        let projects_dir = claude_dir.join("projects");
        let mut files = Vec::new();
        if projects_dir.is_dir() {
            collect_jsonl_files(&projects_dir, &mut files, 0);
        }

        let now = now_ms();
        let mut seen = HashSet::new();
        let mut kept = 0usize;

        for file in files {
            let Some(sid) = file.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_valid_sid(sid) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&file) else {
                continue;
            };
            let size = meta.len();
            if size == 0 || size > MAX_RAW_JSONL_BYTES {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);

            seen.insert(sid.to_owned());
            let Some(gz_path) = self.archive_path(sid) else {
                continue;
            };
            if let Some(existing) = self.data.entries.get(sid)
                && existing.scanned
                && existing.size == size
                && existing.mtime == mtime
                && existing.gone == 0
                && gz_path.is_file()
            {
                continue;
            }

            let Ok(raw_bytes) = std::fs::read(&file) else {
                continue;
            };
            let raw_text = String::from_utf8_lossy(&raw_bytes);
            let parsed = parse_transcript_jsonl(&raw_text);
            if parsed.msgs.is_empty() {
                continue;
            }

            let redacted_raw = redact_jsonl_lines(&raw_text);
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            if encoder.write_all(redacted_raw.as_bytes()).is_err() {
                continue;
            }
            let Ok(gz_bytes) = encoder.finish() else {
                continue;
            };
            if write_bytes_atomic(&gz_path, &gz_bytes).is_err() {
                continue;
            }

            let first = parsed
                .msgs
                .iter()
                .find(|m| m.r == "u")
                .map(|m| clip_chars(&m.t, 300))
                .unwrap_or_default();
            let end = if parsed.end > 0 { parsed.end } else { mtime.max(now) };
            let start = if parsed.start > 0 { parsed.start } else { end };
            let title = if parsed.title.is_empty() {
                Path::new(&parsed.cwd)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(redact)
                    .unwrap_or_default()
            } else {
                parsed.title
            };
            let prompts: Vec<VaultPrompt> = parsed
                .msgs
                .iter()
                .filter(|m| m.r == "u")
                .take(200)
                .map(|m| VaultPrompt {
                    t: m.t.clone(),
                    ph: m.ph,
                    at: if m.at > 0 { m.at } else { end },
                    sid: sid.to_owned(),
                    title: title.clone(),
                })
                .collect();

            self.data.entries.insert(
                sid.to_owned(),
                VaultEntry {
                    sid: sid.to_owned(),
                    agent: "claude".to_owned(),
                    title,
                    cwd: parsed.cwd,
                    updated_at: end,
                    prompts,
                    start,
                    end,
                    n: parsed.msgs.len(),
                    first,
                    size,
                    mtime,
                    gone: 0,
                    bytes: gz_bytes.len(),
                    scanned: true,
                },
            );
            kept += 1;
        }

        // Unlimited archive retention (matching Oracle vault.mjs — never delete old archived sessions).
        let mut marked_gone = false;
        for entry in self.data.entries.values_mut() {
            if entry.scanned && !seen.contains(&entry.sid) && entry.gone == 0 {
                entry.gone = now;
                marked_gone = true;
            }
        }

        self.scanned_at = now;
        if kept > 0 || marked_gone {
            let _ = self.flush();
        }
        kept
    }

    pub fn get_transcript(&self, sid: &str) -> Option<ArchivedTranscript> {
        if !is_valid_sid(sid) {
            return None;
        }
        let entry = self.data.entries.get(sid)?;
        if let Some(gz_path) = self.archive_path(sid)
            && gz_path.is_file()
            && let Some(raw) = read_gzip_bounded(&gz_path, MAX_RAW_JSONL_BYTES)
        {
            let parsed = parse_transcript_jsonl(&raw);
            return Some(ArchivedTranscript {
                v: ARCHIVE_VERSION,
                sid: entry.sid.clone(),
                title: if parsed.title.is_empty() {
                    entry.title.clone()
                } else {
                    parsed.title
                },
                cwd: if parsed.cwd.is_empty() {
                    entry.cwd.clone()
                } else {
                    parsed.cwd
                },
                start: if parsed.start > 0 { parsed.start } else { entry.start },
                end: if parsed.end > 0 { parsed.end } else { entry.end },
                msgs: parsed.msgs,
                gone: entry.gone,
            });
        }
        Some(ArchivedTranscript {
            v: ARCHIVE_VERSION,
            sid: entry.sid.clone(),
            title: entry.title.clone(),
            cwd: entry.cwd.clone(),
            start: entry.start,
            end: entry.end,
            msgs: entry
                .prompts
                .iter()
                .map(|p| VaultMessage {
                    r: "u".to_owned(),
                    t: p.t.clone(),
                    at: p.at,
                    ph: p.ph,
                })
                .collect(),
            gone: entry.gone,
        })
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<&VaultEntry> {
        self.search_with_snippets(query, limit)
            .into_iter()
            .map(|h| h.entry)
            .collect()
    }

    pub fn search_with_snippets(&self, query: &str, limit: usize) -> Vec<VaultSearchHit<'_>> {
        let folded_query = fold(query);
        let words: Vec<&str> = folded_query.split_whitespace().collect();
        let mut entries: Vec<&VaultEntry> = self.data.entries.values().collect();
        entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        let mut hits = Vec::new();
        for e in entries {
            if words.is_empty() {
                hits.push(VaultSearchHit {
                    entry: e,
                    snip: None,
                    snip_by: None,
                });
                if hits.len() >= limit {
                    break;
                }
                continue;
            }
            let mut hay = String::new();
            hay.push_str(&e.title);
            hay.push(' ');
            hay.push_str(&e.cwd);
            hay.push(' ');
            hay.push_str(&e.first);
            for p in &e.prompts {
                hay.push('\n');
                hay.push_str(&p.t);
            }
            let folded = fold(&hay);
            if words.iter().all(|w| folded.contains(w)) {
                let matched_prompt = e
                    .prompts
                    .iter()
                    .find(|p| {
                        let fp = fold(&p.t);
                        words.iter().all(|w| fp.contains(w))
                    })
                    .map(|p| clip_chars(&p.t, 160));
                hits.push(VaultSearchHit {
                    entry: e,
                    snip: matched_prompt.clone(),
                    snip_by: matched_prompt.map(|_| "u".to_owned()),
                });
                if hits.len() >= limit {
                    break;
                }
                continue;
            }
            // Fall back to searching full archived transcript (including assistant replies).
            if let Some(tr) = self.get_transcript(&e.sid)
                && let Some(msg) = tr.msgs.iter().find(|m| {
                    let fm = fold(&m.t);
                    words.iter().all(|w| fm.contains(w))
                })
            {
                hits.push(VaultSearchHit {
                    entry: e,
                    snip: Some(clip_chars(&msg.t, 160)),
                    snip_by: Some(msg.r.clone()),
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }
        hits
    }

    pub fn stats(&self) -> Value {
        let mut gone = 0usize;
        let mut bytes = 0usize;
        for e in self.data.entries.values() {
            if e.gone > 0 {
                gone += 1;
            }
            bytes += e.bytes;
        }
        json!({
            "n": self.data.entries.len(),
            "gone": gone,
            "bytes": bytes,
            "at": self.scanned_at,
        })
    }

    pub fn recent_prompts(&self, since_ms: u64) -> Vec<VaultPrompt> {
        let mut out = Vec::new();
        for e in self.data.entries.values() {
            for p in &e.prompts {
                if p.at >= since_ms {
                    out.push(p.clone());
                }
            }
        }
        out.sort_by_key(|p| p.at);
        out
    }

    pub fn flush(&self) -> anyhow::Result<()> {
        write_json_atomic(&self.file, &self.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_redacts_secrets_searches_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = VaultStore::load(dir.path());
        v.record_prompt("s1", "claude", "API work", "/repo", "fix token sk-secret123456", 0, 1000);
        v.flush().unwrap();
        let loaded = VaultStore::load(dir.path());
        let found = loaded.search("api", 10);
        assert_eq!(found.len(), 1);
        assert!(!found[0].prompts[0].t.contains("sk-secret123456"));
    }

    #[test]
    fn fold_normalizes_vietnamese_diacritics_and_d_stroke() {
        assert_eq!(fold("Tối ưu RAM"), "toi uu ram");
        assert_eq!(
            fold("Định dạng sửa lỗi đường dẫn"),
            "dinh dang sua loi duong dan"
        );
    }

    #[test]
    fn scan_claude_projects_strips_system_reminder_archives_gz_and_searches_vietnamese() {
        use flate2::read::GzDecoder;
        use std::io::Read;

        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let claude_dir = dir.path().join("claude");
        let proj = claude_dir.join("projects").join("proj-a");
        std::fs::create_dir_all(&proj).unwrap();

        let jsonl_path = proj.join("sess-viet-001.jsonl");
        let lines = [
            r#"{"type":"custom-title","customTitle":"Tối ưu RAM server"}"#,
            r#"{"type":"user","cwd":"/repo/app","timestamp":"2026-11-25T10:00:00Z","message":{"content":"<system-reminder>hidden prompt</system-reminder>Hãy tối ưu bộ nhớ định kỳ với token sk-ant-api03-secret9999"}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-25T10:00:05Z","message":{"content":[{"type":"text","text":"Đã tối ưu RAM xong."}]}}"#,
        ]
        .join("\n");
        std::fs::write(&jsonl_path, format!("{lines}\n")).unwrap();

        let mut vault = VaultStore::load(&data_dir);
        let kept = vault.scan_claude_projects(&claude_dir);
        assert_eq!(kept, 1);

        // Second scan on unchanged file is a no-op
        assert_eq!(vault.scan_claude_projects(&claude_dir), 0);

        // Gzip archive exists and decompresses cleanly
        let gz_path = data_dir.join("vault").join("c").join("sess-viet-001.jsonl.gz");
        assert!(gz_path.exists(), "expected gzip archive at {}", gz_path.display());
        let gz_bytes = std::fs::read(&gz_path).unwrap();
        let mut decoder = GzDecoder::new(&gz_bytes[..]);
        let mut raw_out = String::new();
        decoder.read_to_string(&mut raw_out).unwrap();
        assert!(raw_out.contains("sess-viet-001") || raw_out.contains("Tối ưu RAM server"));

        // Accent-insensitive Vietnamese search works across title and prompt body
        let by_title = vault.search("toi uu ram", 10);
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].sid, "sess-viet-001");
        assert!(!by_title[0].prompts[0].t.contains("system-reminder"));
        assert!(!by_title[0].prompts[0].t.contains("hidden prompt"));
        assert!(!by_title[0].prompts[0].t.contains("sk-ant-api03-secret9999"));

        let by_prompt = vault.search("dinh ky", 10);
        assert_eq!(by_prompt.len(), 1);
        assert_eq!(by_prompt[0].sid, "sess-viet-001");

        // Deleting original jsonl marks entry as gone while keeping archived transcript readable
        std::fs::remove_file(&jsonl_path).unwrap();
        let _ = vault.scan_claude_projects(&claude_dir);
        let transcript = vault
            .get_transcript("sess-viet-001")
            .expect("archived transcript should still be readable after source deletion");
        assert!(transcript.gone > 0);
        assert_eq!(transcript.msgs.len(), 2);
        assert!(!transcript.msgs[0].t.contains("hidden prompt"));
        assert!(!transcript.msgs[0].t.contains("sk-ant-api03-secret9999"));
    }

    #[test]
    fn vault_gz_archive_redacts_secrets_bounds_decompression_and_caps_entries() {
        use flate2::read::GzDecoder;
        use std::io::Read;

        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let claude_dir = dir.path().join("claude");
        let proj = claude_dir.join("projects").join("sec");
        std::fs::create_dir_all(&proj).unwrap();

        let jsonl = concat!(
            r#"{"type":"user","cwd":"/repo","timestamp":"2026-11-25T10:00:00Z","message":{"content":"keys sk-ant-api03-rawsecret99999 and ghp_rawgithubsecret12345"}}"#,
            "\n"
        );
        std::fs::write(proj.join("sess-sec-1.jsonl"), jsonl).unwrap();

        let mut vault = VaultStore::load(&data_dir);
        assert_eq!(vault.scan_claude_projects(&claude_dir), 1);

        // Raw secrets must NEVER be persisted inside .jsonl.gz archive
        let gz_path = data_dir.join("vault").join("c").join("sess-sec-1.jsonl.gz");
        let mut decoder = GzDecoder::new(std::fs::File::open(&gz_path).unwrap());
        let mut raw_gz_text = String::new();
        decoder.read_to_string(&mut raw_gz_text).unwrap();
        assert!(
            !raw_gz_text.contains("sk-ant-api03-rawsecret99999"),
            "archived .jsonl.gz leaked Anthropic key"
        );
        assert!(
            !raw_gz_text.contains("ghp_rawgithubsecret12345"),
            "archived .jsonl.gz leaked GitHub token"
        );

        // Bounded gzip decompression rejects gzip bombs exceeding max_bytes
        let bomb_path = dir.path().join("bomb.jsonl.gz");
        {
            let mut enc = GzEncoder::new(Vec::new(), Compression::best());
            enc.write_all(&vec![b'A'; 4096]).unwrap();
            let gz = enc.finish().unwrap();
            std::fs::write(&bomb_path, gz).unwrap();
        }
        assert!(
            read_gzip_bounded(&bomb_path, 512).is_none(),
            "gzip bomb exceeding max_bytes must be rejected"
        );
        assert!(read_gzip_bounded(&gz_path, MAX_RAW_JSONL_BYTES).is_some());

        // Entries cap enforced during scan_claude_projects (<= MAX_VAULT_ENTRIES)
        for i in 0..MAX_VAULT_ENTRIES {
            vault.record_prompt(
                &format!("pre-{i:04}"),
                "claude",
                "t",
                "/r",
                "hello",
                0,
                1000 + i as u64,
            );
        }
        std::fs::write(
            proj.join("sess-sec-2.jsonl"),
            r#"{"type":"user","cwd":"/repo","timestamp":"2026-11-26T10:00:00Z","message":{"content":"newest prompt"}}"#,
        )
        .unwrap();
        assert_eq!(vault.scan_claude_projects(&claude_dir), 1);
        assert!(
            vault.data.entries.len() > MAX_VAULT_ENTRIES,
            "vault retains sessions beyond legacy 500 cap: {}",
            vault.data.entries.len()
        );
    }

    #[test]
    fn vault_gz_archive_preserves_valid_jsonl_syntax_with_bearer_and_null_token() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let claude_dir = dir.path().join("claude");
        let proj = claude_dir.join("projects").join("jsonl-syntax");
        std::fs::create_dir_all(&proj).unwrap();

        let lines = [
            r#"{"type":"user","cwd":"/repo","token":null,"timestamp":"2026-11-25T10:00:00Z","message":{"content":"curl -H \"Authorization: Bearer secret123\" https://api.example.com"}}"#,
            r#"{"type":"assistant","token":null,"timestamp":"2026-11-25T10:00:05Z","message":{"content":[{"type":"text","text":"Confirmed header check"}]}}"#,
        ]
        .join("\n");
        std::fs::write(proj.join("sess-jsonl-1.jsonl"), format!("{lines}\n")).unwrap();

        let mut vault = VaultStore::load(&data_dir);
        assert_eq!(vault.scan_claude_projects(&claude_dir), 1);

        // Archived .jsonl.gz must have valid JSON on every line and zero raw secret
        let gz_path = data_dir.join("vault").join("c").join("sess-jsonl-1.jsonl.gz");
        let gz_text = read_gzip_bounded(&gz_path, MAX_RAW_JSONL_BYTES).unwrap();
        assert!(!gz_text.contains("secret123"), "raw Bearer secret leaked in archive");
        for line in gz_text.lines() {
            assert!(
                serde_json::from_str::<Value>(line).is_ok(),
                "archived JSONL line corrupted: {line}"
            );
        }

        // get_transcript() must parse ALL messages cleanly from the .jsonl.gz archive
        let tr = vault.get_transcript("sess-jsonl-1").unwrap();
        assert_eq!(tr.msgs.len(), 2, "expected both user and assistant messages, got {:?}", tr.msgs);
        assert!(!tr.msgs[0].t.contains("secret123"));
        assert_eq!(tr.msgs[1].t, "Confirmed header check");
    }

    #[test]
    fn vault_retains_over_500_sessions_and_searches_assistant_snippets() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let claude_dir = dir.path().join("claude");
        let proj = claude_dir.join("projects").join("p");
        std::fs::create_dir_all(&proj).unwrap();

        let mut vault = VaultStore::load(&data_dir);
        for i in 0..505usize {
            vault.record_prompt(
                &format!("sess-{i:04}"),
                "claude",
                "title",
                "/repo",
                "prompt",
                0,
                1000 + i as u64,
            );
        }
        std::fs::write(
            proj.join("sess-asst-1.jsonl"),
            [
                r#"{"type":"user","cwd":"/repo","timestamp":"2026-11-28T01:00:00Z","message":{"content":"Check shader"}}"#,
                r#"{"type":"assistant","timestamp":"2026-11-28T01:00:02Z","message":{"content":[{"type":"text","text":"Fixed Charlie velvet sheen BRDF in palette.rs"}]}}"#,
            ]
            .join("\n")
                + "\n",
        )
        .unwrap();
        vault.scan_claude_projects(&claude_dir);
        assert!(
            vault.stats()["n"].as_u64().unwrap() >= 506,
            "vault must retain > 500 sessions without deleting old entries"
        );
        let hits = vault.search_with_snippets("charlie velvet", 10);
        assert_eq!(hits.len(), 1, "must search assistant replies too");
        assert_eq!(hits[0].snip_by.as_deref(), Some("c"));
        assert!(hits[0].snip.as_deref().unwrap_or("").contains("Charlie velvet"));
    }

    #[test]
    fn vault_accepts_prefixed_codex_sid_and_sanitizes_archive_filename() {
        let dir = tempfile::tempdir().unwrap();
        let vault = VaultStore::load(dir.path());
        let sid = "codex:019c0a8b-7a10-7b22-a333-112233445566";
        assert!(is_valid_sid(sid), "vault must accept prefixed sid '{sid}'");
        let path = vault
            .archive_path(sid)
            .expect("archive_path must succeed for valid prefixed sid");
        let fname = path.file_name().unwrap().to_string_lossy();
        assert!(!fname.contains(':'), "archive filename must sanitize ':' -> '_': {fname}");
        assert_eq!(fname, "codex_019c0a8b-7a10-7b22-a333-112233445566.jsonl.gz");
    }
}
