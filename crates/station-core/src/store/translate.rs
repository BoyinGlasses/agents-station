use crate::atomic::write_bytes_atomic;
use crate::redact::redact;
use anyhow::Result;
use regex::Regex;
use reqwest::Url;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const DEFAULT_CACHE_CAP: usize = 3_000;
pub const MAX_BATCH_TRANSLATIONS: usize = 8;
pub const GTX_TIMEOUT: Duration = Duration::from_millis(2_500);
pub const TRANSLATOR_FLUSH_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Debug, Default)]
struct TranslatorInner {
    cache: HashMap<String, String>,
    order: VecDeque<String>,
    queue: VecDeque<String>,
    inflight: HashSet<String>,
    dirty: bool,
    max_entries: usize,
}

#[derive(Debug, Clone)]
pub struct ViTranslator {
    cache_file: PathBuf,
    offline: bool,
    inner: Arc<Mutex<TranslatorInner>>,
}

fn has_vietnamese_diacritics(s: &str) -> bool {
    static VI_RE: OnceLock<Regex> = OnceLock::new();
    let re = VI_RE.get_or_init(|| {
        Regex::new(r"(?i)[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ]")
            .unwrap()
    });
    re.is_match(s)
}

fn has_english_letters(s: &str) -> bool {
    static EN_RE: OnceLock<Regex> = OnceLock::new();
    let re = EN_RE.get_or_init(|| Regex::new(r"(?i)[a-z]{3}").unwrap());
    re.is_match(s)
}

pub fn should_skip_translation(clean_src: &str, locale: &str) -> bool {
    locale != "vi"
        || clean_src.is_empty()
        || has_vietnamese_diacritics(clean_src)
        || !has_english_letters(clean_src)
}

pub fn parse_gtx_response(v: &Value) -> Option<String> {
    let segs = v.get(0)?.as_array()?;
    let mut out = String::new();
    for seg in segs {
        if let Some(piece) = seg.get(0).and_then(Value::as_str) {
            out.push_str(piece);
        }
    }
    let trimmed = out.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

impl TranslatorInner {
    fn insert(&mut self, key: String, val: String) {
        if key.is_empty() || val.is_empty() {
            return;
        }
        if self.cache.contains_key(&key) {
            self.order.retain(|k| k != &key);
        }
        self.cache.insert(key.clone(), val);
        self.order.push_back(key);
        while self.cache.len() > self.max_entries.max(1) {
            if let Some(evicted) = self.order.pop_front() {
                self.cache.remove(&evicted);
            } else {
                break;
            }
        }
        self.dirty = true;
    }

    fn touch(&mut self, key: &str) {
        self.order.retain(|k| k != key);
        self.order.push_back(key.to_owned());
    }
}

impl ViTranslator {
    pub fn new(data_dir: PathBuf) -> Self {
        let enabled = std::env::var("OFFICE_TRANSLATE")
            .map(|v| v != "0")
            .unwrap_or(true);
        Self::with_options(&data_dir, DEFAULT_CACHE_CAP, !enabled)
    }

    pub fn new_offline_for_test(data_dir: PathBuf, max_entries: usize) -> Self {
        Self::with_options(&data_dir, max_entries, true)
    }

    fn with_options(data_dir: &Path, max_entries: usize, offline: bool) -> Self {
        let cache_file = data_dir.join("vi-cache.json");
        let mut inner = TranslatorInner {
            max_entries: max_entries.max(1),
            ..Default::default()
        };
        if let Ok(raw) = std::fs::read_to_string(&cache_file)
            && let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw)
        {
            for (k, v) in map {
                let clean_k = redact(k.trim());
                if !clean_k.is_empty() && !v.trim().is_empty() {
                    inner.insert(clean_k, v);
                }
            }
            inner.dirty = false;
        }
        Self {
            cache_file,
            offline,
            inner: Arc::new(Mutex::new(inner)),
        }
    }

    pub fn prepare_redacted_source(&self, raw_en: &str) -> String {
        redact(raw_en.trim())
    }

    pub fn build_gtx_url(&self, raw_en: &str) -> String {
        let clean = self.prepare_redacted_source(raw_en);
        let mut url = Url::parse("https://translate.googleapis.com/translate_a/single")
            .expect("static valid GTX URL");
        url.query_pairs_mut()
            .append_pair("client", "gtx")
            .append_pair("sl", "en")
            .append_pair("tl", "vi")
            .append_pair("dt", "t")
            .append_pair("q", &clean);
        url.into()
    }

    pub fn insert_cached(&self, src: &str, vi: &str) {
        let clean_src = self.prepare_redacted_source(src);
        let clean_vi = redact(vi.trim());
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(clean_src, clean_vi);
    }

    pub fn cached(&self, raw_en: &str) -> Option<String> {
        let clean = self.prepare_redacted_source(raw_en);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = guard.cache.get(&clean).cloned() {
            guard.touch(&clean);
            Some(hit)
        } else {
            None
        }
    }

    /// Always redacts before checking cache or enqueueing. Returns `Some(vi)` immediately
    /// when cached; returns `None` when skipped (`locale != "vi"`, non-English, or offline)
    /// or queued for background translation.
    pub fn lookup_or_enqueue(&self, raw_en: &str, locale: &str) -> Option<String> {
        let clean = self.prepare_redacted_source(raw_en);
        if should_skip_translation(&clean, locale) {
            return None;
        }
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = guard.cache.get(&clean).cloned() {
            guard.touch(&clean);
            return Some(hit);
        }
        if !self.offline && !guard.inflight.contains(&clean) {
            guard.inflight.insert(clean.clone());
            guard.queue.push_back(clean);
        }
        None
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn pending_len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).queue.len()
    }

    pub fn take_batch(&self, max_batch: usize) -> Vec<String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let n = max_batch.min(guard.queue.len());
        guard.queue.drain(..n).collect()
    }

    pub fn finish_queued(&self, src: &str, translated: Option<&str>) {
        let clean_src = self.prepare_redacted_source(src);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.inflight.remove(&clean_src);
        if let Some(vi) = translated.map(str::trim).filter(|v| !v.is_empty()) {
            let clean_vi = redact(vi);
            if clean_vi != clean_src {
                guard.insert(clean_src, clean_vi);
            }
        }
    }

    pub async fn translate_queued_batch(&self, client: &reqwest::Client) -> Vec<(String, String)> {
        if self.offline {
            return Vec::new();
        }
        let batch = self.take_batch(MAX_BATCH_TRANSLATIONS);
        if batch.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for src in batch {
            let url = self.build_gtx_url(&src);
            let res = client.get(&url).timeout(GTX_TIMEOUT).send().await;
            let translated = match res {
                Ok(resp) if resp.status().is_success() => resp
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| parse_gtx_response(&v)),
                _ => None,
            };
            self.finish_queued(&src, translated.as_deref());
            if let Some(vi) = translated
                && !vi.is_empty()
                && vi != src
            {
                out.push((src, vi));
            }
        }
        out
    }

    pub fn flush_sync(&self) -> Result<()> {
        let snapshot = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.dirty = false;
            guard.cache.clone()
        };
        if let Some(parent) = self.cache_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(&snapshot)?;
        write_bytes_atomic(&self.cache_file, &bytes)?;
        Ok(())
    }

    pub fn flush_if_dirty(&self) -> Result<bool> {
        let snapshot = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.dirty {
                return Ok(false);
            }
            guard.dirty = false;
            guard.cache.clone()
        };
        if let Some(parent) = self.cache_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(&snapshot)?;
        write_bytes_atomic(&self.cache_file, &bytes)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translator_redacts_secrets_before_keying_or_building_request_and_caps_lru() {
        let tmp = tempfile::tempdir().unwrap();
        let tr = ViTranslator::new_offline_for_test(tmp.path().to_path_buf(), 3);
        let key = tr
            .prepare_redacted_source("Reading token sk-ant-api03-ABCDEF1234567890ABCD from .env");
        assert!(!key.contains("sk-ant-api03"));
        let gtx_url = tr.build_gtx_url("Bearer sk-ant-api03-ABCDEF1234567890ABCD failed");
        assert!(!gtx_url.contains("sk-ant-api03"));
        tr.insert_cached("one", "một");
        tr.insert_cached("two", "hai");
        tr.insert_cached("three", "ba");
        tr.insert_cached("four", "bốn");
        assert_eq!(tr.len(), 3);
        assert!(tr.cached("one").is_none());
        tr.flush_sync().unwrap();
        assert!(tmp.path().join("vi-cache.json").exists());

        // Reload from disk preserves cached entries
        let reloaded = ViTranslator::new_offline_for_test(tmp.path().to_path_buf(), 3);
        assert_eq!(reloaded.len(), 3);
        assert_eq!(reloaded.cached("four").as_deref(), Some("bốn"));
    }

    #[test]
    fn translator_skips_non_vi_locale_already_vi_and_parses_gtx_payload() {
        let tmp = tempfile::tempdir().unwrap();
        let tr = ViTranslator::with_options(tmp.path(), 16, false);
        // Non-vi locale -> skipped cleanly without enqueueing
        assert_eq!(tr.lookup_or_enqueue("Checking tests", "en"), None);
        assert_eq!(tr.pending_len(), 0);
        // Already Vietnamese -> skipped without enqueueing
        assert_eq!(tr.lookup_or_enqueue("Đang kiểm tra mã nguồn", "vi"), None);
        assert_eq!(tr.pending_len(), 0);
        // Valid English in vi locale -> queued (deduped) and returns cached hit once resolved
        assert_eq!(
            tr.lookup_or_enqueue("Checking token sk-secret1234567890", "vi"),
            None
        );
        assert_eq!(
            tr.lookup_or_enqueue("Checking token sk-secret1234567890", "vi"),
            None
        );
        assert_eq!(tr.pending_len(), 1);
        let batch = tr.take_batch(8);
        assert_eq!(batch.len(), 1);
        assert!(!batch[0].contains("sk-secret1234567890"));
        let parsed = parse_gtx_response(&serde_json::json!([
            [["Đang kiểm tra ", "Checking "], ["mã bảo mật", "token"]],
            null,
            "en"
        ]))
        .unwrap();
        tr.finish_queued(&batch[0], Some(&parsed));
        assert_eq!(
            tr.lookup_or_enqueue(&batch[0], "vi").as_deref(),
            Some("Đang kiểm tra mã bảo mật")
        );
    }
}
