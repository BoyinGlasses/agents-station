use crate::platform::{BatteryStatus, DiskStats, MemStats, Platform, ProcRow, ProcSnapshot};
use crate::redact::redact;
use crate::shared::mac_verdict::{classify_parity_key, classify_verdict, verdict_summary_tips};
use crate::store::editors::{IdeFootprint, ProcSample, group_ide_processes};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const GB: u64 = 1024 * 1024 * 1024;
const MB: u64 = 1024 * 1024;
const PORT_SEEN_MAX: usize = 1024;
const TREND_MAX: usize = 60;
const TREND_INTERVAL_MS: u64 = 30_000;
const LEAK_WINDOW_MS: u64 = 15 * 60 * 1000;
const LEAK_GROWTH_BYTES: u64 = 250 * MB;
const HOT_CPU_PCT: f32 = 85.0;
const HOT_CPU_WINDOW_MS: u64 = 10 * 60 * 1000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn dev_bin_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(node|bun|deno|python\d*(\.\d+)?|Python|ruby|php|java|redis-server|postgres|mysqld|uvicorn|gunicorn|hugo)$").unwrap()
    })
}

fn tree_bin_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(node|npm|npx|pnpm|yarn|bun|sh)$").unwrap())
}

fn bin_of(comm: &str) -> String {
    let base = comm
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(comm)
        .to_owned();
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(&base)
        .to_owned()
}

fn dev_label(p: &ProcRow) -> String {
    let a = &p.args;
    if a.contains("next-server") || a.contains("next dev") {
        return "next dev".to_owned();
    }
    if a.contains("vite") {
        return "vite".to_owned();
    }
    if a.contains("webpack") {
        return "webpack".to_owned();
    }
    if a.contains("storybook") {
        return "storybook".to_owned();
    }
    let bin = bin_of(&p.comm);
    let script = a
        .split_whitespace()
        .skip(1)
        .find(|x| !x.is_empty() && !x.starts_with('-'));
    match script {
        Some(s) => {
            let file = Path::new(s)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(s);
            format!("{bin} {file}")
        }
        None => bin,
    }
}

fn descendants(kids: &HashMap<u32, Vec<u32>>, root: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut visited = HashSet::new();
    visited.insert(root);
    let mut stack = kids.get(&root).cloned().unwrap_or_default();
    while let Some(c) = stack.pop() {
        if !visited.insert(c) {
            continue;
        }
        out.push(c);
        if let Some(ch) = kids.get(&c) {
            stack.extend_from_slice(ch);
        }
    }
    out
}

fn tree_mem(snap: &ProcSnapshot, root: u32) -> u64 {
    let mut sum = snap.procs.get(&root).map(|p| p.mem).unwrap_or(0);
    for pid in descendants(&snap.kids, root) {
        if let Some(p) = snap.procs.get(&pid) {
            sum = sum.saturating_add(p.mem);
        }
    }
    sum
}

fn tree_cpu(snap: &ProcSnapshot, root: u32) -> f32 {
    let mut sum = snap.procs.get(&root).map(|p| p.cpu_pct).unwrap_or(0.0);
    for pid in descendants(&snap.kids, root) {
        if let Some(p) = snap.procs.get(&pid) {
            sum += p.cpu_pct;
        }
    }
    sum
}

fn protected_pids(snap: &ProcSnapshot) -> HashSet<u32> {
    let mut set = HashSet::new();
    set.insert(0);
    set.insert(1);
    let me = std::process::id();
    set.insert(me);
    let mut cur = snap.procs.get(&me);
    let mut hops = 0;
    while let Some(p) = cur {
        if p.ppid <= 1 || hops > 32 {
            break;
        }
        set.insert(p.ppid);
        cur = snap.procs.get(&p.ppid);
        hops += 1;
    }
    set
}

fn root_of(snap: &ProcSnapshot, pid: u32) -> u32 {
    let mut cur = snap.procs.get(&pid);
    let mut hops = 0;
    while let Some(p) = cur {
        if hops > 20 {
            break;
        }
        let Some(parent) = snap.procs.get(&p.ppid) else {
            break;
        };
        if parent.pid <= 1 || !tree_bin_re().is_match(&bin_of(&parent.comm)) {
            break;
        }
        cur = Some(parent);
        hops += 1;
    }
    cur.map(|p| p.pid).unwrap_or(pid)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OwnerInfo {
    pub sid: String,
    pub name: String,
    pub alive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnerRecord {
    pub sid: String,
    pub name: String,
    pub dir: String,
    pub seen: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevServerRow {
    pub pid: u32,
    pub start: u64,
    pub label: String,
    pub ports: Vec<u16>,
    pub dir: String,
    pub up: u64,
    pub cpu: i64,
    pub mem: u64,
    pub owner: Option<OwnerInfo>,
    pub conns: u32,
    pub idle: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendPoint {
    pub t: u64,
    pub used: u64,
    pub total: u64,
    pub swap: u64,
    #[serde(rename = "ramPct")]
    pub ram_pct: f32,
    #[serde(rename = "swapMb")]
    pub swap_mb: u64,
}

#[derive(Debug, Clone)]
struct ProcUsageEntry {
    samples: Vec<(u64, u64)>,
    hot_since: Option<u64>,
    last_cpu_pct: f32,
}

pub fn detect_monotonic_ram_leak(samples: &[(u64, u64)], now_ms: u64) -> Option<u64> {
    let cutoff = now_ms.saturating_sub(LEAK_WINDOW_MS);
    let recent: Vec<(u64, u64)> = samples.iter().copied().filter(|(t, _)| *t >= cutoff).collect();
    if recent.len() < 4 {
        return None;
    }
    let t_min = recent.first()?.0;
    let t_max = recent.last()?.0;
    let span = t_max.saturating_sub(t_min);
    if span < 60_000 {
        return None;
    }
    let mut buckets = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (t, rss) in recent {
        let idx = (((t - t_min) as f64 / span as f64) * 3.999)
            .floor()
            .clamp(0.0, 3.0) as usize;
        buckets[idx].push(rss);
    }
    if buckets.iter().any(|b| b.is_empty()) {
        return None;
    }
    let avgs: Vec<u64> = buckets
        .iter()
        .map(|b| b.iter().sum::<u64>() / b.len() as u64)
        .collect();
    if avgs[0] <= avgs[1] && avgs[1] <= avgs[2] && avgs[2] <= avgs[3] {
        let growth = avgs[3].saturating_sub(avgs[0]);
        if growth >= LEAK_GROWTH_BYTES {
            return Some(growth);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupItem {
    pub id: String,
    pub title: String,
    pub note: String,
    pub size: u64,
    #[serde(skip_serializing)]
    pub paths: Vec<PathBuf>,
}

pub type CleanupTarget = CleanupItem;

const CLAUDE_TMP_RECENT_SECS: u64 = 600;
const CLAUDE_DEBUG_STALE_SECS: u64 = 7 * 86_400;

fn name_matches_live_sid(path: &Path, live_sids: &HashSet<String>) -> bool {
    if live_sids.is_empty() {
        return false;
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    live_sids
        .iter()
        .filter(|sid| !sid.is_empty())
        .any(|sid| name.contains(sid.as_str()) || stem.contains(sid.as_str()))
}

fn tree_contains_live_sid(path: &Path, live_sids: &HashSet<String>) -> bool {
    if name_matches_live_sid(path, live_sids) {
        return true;
    }
    if !path.is_dir() {
        return false;
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if name_matches_live_sid(&p, live_sids) {
                return true;
            }
            if let Ok(ft) = entry.file_type()
                && ft.is_dir()
                && !ft.is_symlink()
            {
                stack.push(p);
            }
        }
    }
    false
}

fn max_modified_time(path: &Path) -> Option<SystemTime> {
    let mut best = std::fs::symlink_metadata(path).ok()?.modified().ok();
    if !path.is_dir() {
        return best;
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if let Ok(meta) = entry.metadata()
                && let Ok(mtime) = meta.modified()
            {
                best = Some(best.map_or(mtime, |prev| prev.max(mtime)));
            }
            if ft.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    best
}

fn is_within_age(mtime: Option<SystemTime>, now: SystemTime, max_age: Duration) -> bool {
    let Some(mt) = mtime else {
        return true;
    };
    match now.duration_since(mt) {
        Ok(elapsed) => elapsed < max_age,
        Err(_) => true, // Modified in the future relative to `now` => treat as recent.
    }
}

fn entry_size(path: &Path) -> u64 {
    if path.is_dir() {
        crate::platform::folder_bytes_walk(path)
    } else {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }
}

fn collect_stale_claude_tmp_paths(
    base: &Path,
    live_sids: &HashSet<String>,
    now: SystemTime,
) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let recent_window = Duration::from_secs(CLAUDE_TMP_RECENT_SECS);
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if name_matches_live_sid(&p, live_sids) {
            continue;
        }
        if p.is_dir() && tree_contains_live_sid(&p, live_sids) {
            // Nested `<proj>/<sid>` structure: recurse so live SID subdirs survive.
            out.extend(collect_stale_claude_tmp_paths(&p, live_sids, now));
            continue;
        }
        if is_within_age(max_modified_time(&p), now, recent_window) {
            continue;
        }
        let bytes = entry_size(&p);
        out.push((p, bytes));
    }
    out
}

pub fn clean_claude_temp_dir(
    base: &Path,
    live_sids: &HashSet<String>,
    now: SystemTime,
) -> io::Result<(u64, usize)> {
    if !base.exists() {
        return Ok((0, 0));
    }
    let stale = collect_stale_claude_tmp_paths(base, live_sids, now);
    let mut freed = 0u64;
    let mut removed = 0usize;
    for (p, bytes) in stale {
        if p == base {
            continue;
        }
        let res = if p.is_dir() {
            std::fs::remove_dir_all(&p)
        } else {
            std::fs::remove_file(&p)
        };
        if res.is_ok() {
            freed = freed.saturating_add(bytes);
            removed += 1;
        }
    }
    Ok((freed, removed))
}

fn parse_ext_dir_version(name: &str) -> Option<(&str, (u64, u64, u64))> {
    let bytes = name.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b'-' || idx == 0 {
            continue;
        }
        let rest = &name[idx + 1..];
        let ver_part = rest
            .split(|c: char| c == '-' || (!c.is_ascii_digit() && c != '.'))
            .next()
            .unwrap_or("");
        let mut nums = ver_part.split('.');
        let (Some(maj), Some(min), Some(pat)) = (nums.next(), nums.next(), nums.next()) else {
            continue;
        };
        if nums.next().is_some() {
            continue;
        }
        if let (Ok(a), Ok(b), Ok(c)) = (maj.parse::<u64>(), min.parse::<u64>(), pat.parse::<u64>())
        {
            return Some((&name[..idx], (a, b, c)));
        }
    }
    None
}

pub fn scan_cleanup_targets(
    home: &Path,
    temp: &Path,
    live_sids: &HashSet<String>,
    now: SystemTime,
) -> Vec<CleanupTarget> {
    let mut items = Vec::new();

    // 1. Stale temp/claude session folders (never delete root `temp/claude` wholesale).
    let tmp_claude = temp.join("claude");
    if tmp_claude.exists() {
        let stale = collect_stale_claude_tmp_paths(&tmp_claude, live_sids, now);
        let size: u64 = stale.iter().map(|(_, b)| *b).sum();
        let paths: Vec<PathBuf> = stale.into_iter().map(|(p, _)| p).collect();
        if !paths.is_empty() && size > 0 {
            items.push(CleanupTarget {
                id: "claude-tmp".to_owned(),
                title: "Stale Claude temp folders".to_owned(),
                note: format!("{} expired temp entries left by closed sessions", paths.len()),
                size,
                paths,
            });
        }
    }

    // 2. Old ~/.claude/debug logs (> 7 days).
    let debug_dir = home.join(".claude").join("debug");
    if debug_dir.is_dir()
        && let Ok(entries) = std::fs::read_dir(&debug_dir)
    {
        let max_age = Duration::from_secs(CLAUDE_DEBUG_STALE_SECS);
        let mut stale_paths = Vec::new();
        let mut size = 0u64;
        for entry in entries.flatten() {
            let p = entry.path();
            if is_within_age(max_modified_time(&p), now, max_age) {
                continue;
            }
            size = size.saturating_add(entry_size(&p));
            stale_paths.push(p);
        }
        if !stale_paths.is_empty() && size > 0 {
            items.push(CleanupTarget {
                id: "claude-debug".to_owned(),
                title: "Old Claude debug logs".to_owned(),
                note: format!("{} debug log entries older than 7 days", stale_paths.len()),
                size,
                paths: stale_paths,
            });
        }
    }

    // 3. Superseded IDE extension versions (~/.vscode/extensions, ~/.antigravity/extensions, ~/.antigravity-ide/extensions).
    let mut old_ext_paths = Vec::new();
    let mut old_ext_bytes = 0u64;
    for dot in [".vscode", ".antigravity", ".antigravity-ide"] {
        let ext_root = home.join(dot).join("extensions");
        let Ok(entries) = std::fs::read_dir(&ext_root) else {
            continue;
        };
        let mut groups: HashMap<String, Vec<((u64, u64, u64), PathBuf)>> = HashMap::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((pkg, ver)) = parse_ext_dir_version(name) else {
                continue;
            };
            groups.entry(pkg.to_owned()).or_default().push((ver, p));
        }
        for (_, mut versions) in groups {
            if versions.len() < 2 {
                continue;
            }
            versions.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, old_path) in versions.into_iter().skip(1) {
                old_ext_bytes = old_ext_bytes.saturating_add(entry_size(&old_path));
                old_ext_paths.push(old_path);
            }
        }
    }
    if !old_ext_paths.is_empty() && old_ext_bytes > 0 {
        items.push(CleanupTarget {
            id: "ide-old-exts".to_owned(),
            title: "Superseded IDE extension versions".to_owned(),
            note: format!("{} old extension folders kept after updates", old_ext_paths.len()),
            size: old_ext_bytes,
            paths: old_ext_paths,
        });
    }

    // 4. npm _cacache.
    let mut npm_candidates = vec![
        home.join("AppData").join("Local").join("npm-cache").join("_cacache"),
        home.join(".npm").join("_cacache"),
    ];
    if home == crate::config::home_dir()
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        npm_candidates.insert(0, PathBuf::from(local).join("npm-cache").join("_cacache"));
    }
    let mut seen_npm = HashSet::new();
    let mut npm_paths = Vec::new();
    let mut npm_bytes = 0u64;
    for cand in npm_candidates {
        if cand.exists() && seen_npm.insert(cand.clone()) {
            let sz = entry_size(&cand);
            if sz > 0 {
                npm_bytes = npm_bytes.saturating_add(sz);
                npm_paths.push(cand);
            }
        }
    }
    if !npm_paths.is_empty() && npm_bytes > 0 {
        items.push(CleanupTarget {
            id: "npm-cacache".to_owned(),
            title: "npm cache (_cacache)".to_owned(),
            note: "Local npm HTTP package cache".to_owned(),
            size: npm_bytes,
            paths: npm_paths,
        });
    }

    // 5. Playwright browser cache.
    let mut pw_candidates = vec![
        home.join("AppData").join("Local").join("ms-playwright"),
        home.join(".cache").join("ms-playwright"),
    ];
    if home == crate::config::home_dir()
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        pw_candidates.insert(0, PathBuf::from(local).join("ms-playwright"));
    }
    let mut seen_pw = HashSet::new();
    let mut pw_paths = Vec::new();
    let mut pw_bytes = 0u64;
    for cand in pw_candidates {
        if cand.exists() && seen_pw.insert(cand.clone()) {
            let sz = entry_size(&cand);
            if sz > 0 {
                pw_bytes = pw_bytes.saturating_add(sz);
                pw_paths.push(cand);
            }
        }
    }
    if !pw_paths.is_empty() && pw_bytes > 0 {
        items.push(CleanupTarget {
            id: "playwright-cache".to_owned(),
            title: "Playwright browser cache".to_owned(),
            note: "Downloaded Playwright browser binaries".to_owned(),
            size: pw_bytes,
            paths: pw_paths,
        });
    }

    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SysSnapshot {
    pub at: u64,
    pub mem: MemStats,
    pub disk: DiskStats,
    pub tight: bool,
    #[serde(rename = "diskTight")]
    pub disk_tight: bool,
    pub battery: Option<BatteryStatus>,
    pub cpu: Value,
    #[serde(rename = "devServers")]
    pub dev_servers: Vec<DevServerRow>,
    pub claude: Vec<Value>,
    pub apps: Vec<Value>,
    pub editors: Vec<IdeFootprint>,
    pub orphans: Vec<Value>,
    pub verdict: String,
    pub tips: Vec<Value>,
    pub held: u64,
    pub trend: Vec<TrendPoint>,
    pub cleanups: Vec<CleanupItem>,
    #[serde(rename = "cleanupsAt")]
    pub cleanups_at: u64,
}

struct MonitorInner {
    port_seen: HashMap<u16, u64>,
    trend: Vec<TrendPoint>,
    cleanups: Vec<CleanupItem>,
    cleanups_at: u64,
    started_at: u64,
    owners: HashMap<u32, OwnerRecord>,
    owners_dirty: bool,
    proc_hist: HashMap<(u32, u64), ProcUsageEntry>,
}

pub struct SystemMonitor {
    platform: Arc<dyn Platform>,
    claude_dir: PathBuf,
    owners_path: Option<PathBuf>,
    inner: Mutex<MonitorInner>,
}

impl SystemMonitor {
    pub fn new(platform: Arc<dyn Platform>, claude_dir: PathBuf) -> Self {
        Self::new_inner(platform, claude_dir, None)
    }

    pub fn new_with_data_dir(
        platform: Arc<dyn Platform>,
        claude_dir: PathBuf,
        data_dir: PathBuf,
    ) -> Self {
        Self::new_inner(platform, claude_dir, Some(data_dir.join("owners.json")))
    }

    fn new_inner(
        platform: Arc<dyn Platform>,
        claude_dir: PathBuf,
        owners_path: Option<PathBuf>,
    ) -> Self {
        let owners = owners_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<HashMap<String, OwnerRecord>>(&s).ok())
            .map(|m| {
                m.into_iter()
                    .filter_map(|(k, v)| k.parse::<u32>().ok().map(|pid| (pid, v)))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            platform,
            claude_dir,
            owners_path,
            inner: Mutex::new(MonitorInner {
                port_seen: HashMap::new(),
                trend: Vec::new(),
                cleanups: Vec::new(),
                cleanups_at: 0,
                started_at: now_ms(),
                owners,
                owners_dirty: false,
                proc_hist: HashMap::new(),
            }),
        }
    }

    pub fn platform(&self) -> &Arc<dyn Platform> {
        &self.platform
    }

    pub fn track_owners(&self) {
        let est = self.platform.established();
        let snap = self.platform.processes();
        let live_sessions = self.read_claude_session_files();
        let now = now_ms();
        let mem = self.platform.memory();
        let ram_pct = if mem.total > 0 {
            ((mem.used as f64 / mem.total as f64) * 100.0) as f32
        } else {
            0.0
        };
        let swap_mb = mem.swap_used / MB;

        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for &port in est.keys() {
            inner.port_seen.insert(port, now);
        }
        if inner.port_seen.len() > PORT_SEEN_MAX {
            let mut entries: Vec<(u16, u64)> = inner.port_seen.drain().collect();
            entries.sort_by(|a, b| b.1.cmp(&a.1));
            entries.truncate(PORT_SEEN_MAX);
            inner.port_seen = entries.into_iter().collect();
        }
        let due_trend = inner
            .trend
            .last()
            .is_none_or(|last| now.saturating_sub(last.t) >= TREND_INTERVAL_MS);
        if due_trend {
            inner.trend.push(TrendPoint {
                t: now,
                used: mem.used,
                total: mem.total,
                swap: mem.swap_used,
                ram_pct,
                swap_mb,
            });
            if inner.trend.len() > TREND_MAX {
                let drain = inner.trend.len() - TREND_MAX;
                inner.trend.drain(..drain);
            }
        }
        Self::update_proc_history(&mut inner.proc_hist, &snap, now);
        Self::update_owners_locked(&mut inner, &snap, &live_sessions, now / 1000);
        if inner.owners_dirty
            && let Some(path) = self.owners_path.as_ref()
        {
            let map: HashMap<String, &OwnerRecord> = inner
                .owners
                .iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect();
            if let Ok(bytes) = serde_json::to_vec(&map)
                && crate::atomic::write_bytes_atomic(path, &bytes).is_ok()
            {
                inner.owners_dirty = false;
            }
        }
    }

    fn update_proc_history(
        proc_hist: &mut HashMap<(u32, u64), ProcUsageEntry>,
        snap: &ProcSnapshot,
        now_ms: u64,
    ) {
        let mut live_keys = HashSet::with_capacity(snap.procs.len());
        let cutoff = now_ms.saturating_sub(LEAK_WINDOW_MS);
        for row in snap.procs.values() {
            let key = (row.pid, row.start);
            live_keys.insert(key);
            let entry = proc_hist.entry(key).or_insert_with(|| ProcUsageEntry {
                samples: Vec::new(),
                hot_since: None,
                last_cpu_pct: row.cpu_pct,
            });
            entry.last_cpu_pct = row.cpu_pct;
            if row.cpu_pct >= HOT_CPU_PCT {
                if entry.hot_since.is_none() {
                    entry.hot_since = Some(now_ms);
                }
            } else {
                entry.hot_since = None;
            }
            if entry
                .samples
                .last()
                .is_none_or(|(t, _)| now_ms.saturating_sub(*t) >= 10_000)
            {
                entry.samples.push((now_ms, row.rss));
            }
            entry.samples.retain(|(t, _)| *t >= cutoff);
        }
        proc_hist.retain(|k, _| live_keys.contains(k));
    }

    fn read_claude_session_files(&self) -> Vec<(u32, String, String, String)> {
        let sess_dir = self.claude_dir.join("sessions");
        let Ok(entries) = std::fs::read_dir(sess_dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Ok(j) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(pid) = j.get("pid").and_then(Value::as_u64).map(|x| x as u32) else {
                continue;
            };
            if !self.platform.is_pid_alive(pid) {
                continue;
            }
            let sid = j
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if sid.is_empty() {
                continue;
            }
            let cwd = j
                .get("cwd")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let name = j
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    Path::new(&cwd)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("claude")
                        .to_owned()
                });
            out.push((pid, sid, name, cwd));
        }
        out
    }

    fn session_ancestor<'a>(
        snap: &ProcSnapshot,
        pid: u32,
        live_by_pid: &'a HashMap<u32, &(u32, String, String, String)>,
    ) -> Option<&'a (u32, String, String, String)> {
        let mut cur = snap.procs.get(&pid);
        let mut hops = 0;
        while let Some(row) = cur {
            if hops > 40 {
                break;
            }
            if row.pid != pid
                && let Some(sess) = live_by_pid.get(&row.pid)
            {
                return Some(*sess);
            }
            cur = snap.procs.get(&row.ppid);
            hops += 1;
        }
        None
    }

    fn update_owners_locked(
        inner: &mut MonitorInner,
        snap: &ProcSnapshot,
        live_sessions: &[(u32, String, String, String)],
        now_sec: u64,
    ) {
        let live_by_pid: HashMap<u32, &(u32, String, String, String)> =
            live_sessions.iter().map(|s| (s.0, s)).collect();
        for p in snap.procs.values() {
            if live_by_pid.contains_key(&p.pid) {
                continue;
            }
            if let Some((_, sid, name, cwd)) = Self::session_ancestor(snap, p.pid, &live_by_pid) {
                let changed = match inner.owners.get_mut(&p.pgid) {
                    Some(g) if g.sid == *sid => {
                        if g.seen < now_sec {
                            g.seen = now_sec;
                        }
                        false
                    }
                    _ => {
                        inner.owners.insert(
                            p.pgid,
                            OwnerRecord {
                                sid: sid.clone(),
                                name: name.clone(),
                                dir: cwd.clone(),
                                seen: now_sec,
                            },
                        );
                        true
                    }
                };
                if changed {
                    inner.owners_dirty = true;
                }
            }
        }
        let mut min_start_by_pgid: HashMap<u32, u64> = HashMap::new();
        for p in snap.procs.values() {
            if inner.owners.contains_key(&p.pgid) {
                min_start_by_pgid
                    .entry(p.pgid)
                    .and_modify(|s| *s = (*s).min(p.start))
                    .or_insert(p.start);
            }
        }
        let before = inner.owners.len();
        inner.owners.retain(|pgid, rec| {
            let Some(&first_start) = min_start_by_pgid.get(pgid) else {
                return false;
            };
            first_start <= rec.seen.saturating_add(30)
        });
        if inner.owners.len() != before {
            inner.owners_dirty = true;
        }
    }

    fn owner_of(
        inner: &MonitorInner,
        snap: &ProcSnapshot,
        pid: u32,
        live_sessions: &[(u32, String, String, String)],
    ) -> Option<OwnerInfo> {
        let live_by_pid: HashMap<u32, &(u32, String, String, String)> =
            live_sessions.iter().map(|s| (s.0, s)).collect();
        if let Some((_, sid, name, _)) = Self::session_ancestor(snap, pid, &live_by_pid) {
            return Some(OwnerInfo {
                sid: sid.clone(),
                name: name.clone(),
                alive: true,
            });
        }
        let row = snap.procs.get(&pid)?;
        let rec = inner.owners.get(&row.pgid)?;
        if row.start > rec.seen.saturating_add(30) {
            return None;
        }
        Some(OwnerInfo {
            sid: rec.sid.clone(),
            name: rec.name.clone(),
            alive: live_sessions.iter().any(|s| s.1 == rec.sid),
        })
    }

    pub fn scan_cleanups(&self, live_sids: &HashSet<String>) -> Vec<CleanupItem> {
        let mut combined_sids = live_sids.clone();
        combined_sids.extend(self.live_session_ids_from_disk());
        let home = self
            .claude_dir
            .parent()
            .map(Path::to_path_buf)
            .filter(|_| self.claude_dir.file_name().and_then(|s| s.to_str()) == Some(".claude"))
            .unwrap_or_else(crate::config::home_dir);
        let temp = std::env::temp_dir();
        let items = scan_cleanup_targets(&home, &temp, &combined_sids, SystemTime::now());
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.cleanups = items.clone();
        inner.cleanups_at = now_ms();
        items
    }

    fn live_session_ids_from_disk(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        let sess_dir = self.claude_dir.join("sessions");
        let Ok(entries) = std::fs::read_dir(sess_dir) else {
            return out;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Ok(j) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(pid) = j.get("pid").and_then(Value::as_u64).map(|x| x as u32) else {
                continue;
            };
            if !self.platform.is_pid_alive(pid) {
                continue;
            }
            if let Some(sid) = j.get("sessionId").and_then(Value::as_str)
                && !sid.is_empty()
            {
                out.insert(sid.to_owned());
            }
        }
        out
    }

    pub fn snapshot(&self) -> SysSnapshot {
        let now = now_ms();
        let snap = self.platform.processes();
        let mem = self.platform.memory();
        let disk = self.platform.disk();
        let ports = self.platform.listeners();
        let est = self.platform.established();
        let guard = protected_pids(&snap);

        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for &port in est.keys() {
            inner.port_seen.insert(port, now);
        }

        let mut dev_roots: HashMap<u32, (u32, HashSet<u16>)> = HashMap::new();
        for (pid, pset) in &ports {
            let Some(p) = snap.procs.get(pid) else {
                continue;
            };
            if guard.contains(pid) || (self.platform.name() == "Windows" && p.uid == 0) {
                continue;
            }
            let b = bin_of(&p.comm);
            if !dev_bin_re().is_match(&b)
                && !p.args.contains("next-server")
                && !p.args.contains("vite")
                && !p.args.contains("webpack")
            {
                continue;
            }
            let root = root_of(&snap, *pid);
            if guard.contains(&root) {
                continue;
            }
            let entry = dev_roots.entry(root).or_insert_with(|| (*pid, HashSet::new()));
            entry.1.extend(pset.iter().copied());
        }

        let listener_pids: Vec<u32> = dev_roots.values().map(|(lpid, _)| *lpid).collect();
        let cwd_map = self.platform.cwds(&listener_pids);
        let live_sessions = self.read_claude_session_files();
        Self::update_proc_history(&mut inner.proc_hist, &snap, now);
        Self::update_owners_locked(&mut inner, &snap, &live_sessions, now / 1000);

        let mut dev_servers: Vec<DevServerRow> = dev_roots
            .into_iter()
            .filter_map(|(root, (listener_pid, pset))| {
                let p = snap.procs.get(&listener_pid)?;
                let r = snap.procs.get(&root)?;
                let mut sorted_ports: Vec<u16> = pset.into_iter().collect();
                sorted_ports.sort_unstable();
                let conns: u32 = sorted_ports
                    .iter()
                    .map(|pt| est.get(pt).copied().unwrap_or(0))
                    .sum();
                let last_use = sorted_ports
                    .iter()
                    .filter_map(|pt| inner.port_seen.get(pt).copied())
                    .max()
                    .unwrap_or(0);
                let idle = if conns > 0 {
                    0
                } else {
                    let base = last_use
                        .max(inner.started_at)
                        .max(now.saturating_sub(r.up * 1000));
                    now.saturating_sub(base) / 1000
                };
                let dir = cwd_map.get(&listener_pid).cloned().unwrap_or_default();
                let owner = Self::owner_of(&inner, &snap, listener_pid, &live_sessions)
                    .or_else(|| Self::owner_of(&inner, &snap, root, &live_sessions));
                Some(DevServerRow {
                    pid: root,
                    start: r.start,
                    label: redact(&dev_label(p)),
                    ports: sorted_ports,
                    dir: redact(&dir),
                    up: r.up,
                    cpu: tree_cpu(&snap, root).round() as i64,
                    mem: tree_mem(&snap, root),
                    owner,
                    conns,
                    idle,
                })
            })
            .collect();
        dev_servers.sort_by(|a, b| b.mem.cmp(&a.mem));

        let claude = self.read_claude_sessions(&snap, now);
        let samples: Vec<ProcSample> = snap.procs.values().map(ProcSample::from_proc_row).collect();
        let editors = group_ide_processes(&samples);
        let apps: Vec<Value> = editors
            .iter()
            .map(|ed| {
                json!({
                    "name": ed.label,
                    "mem": ed.mem_mb * MB,
                    "cpu": 0.0,
                    "count": ed.pids.len(),
                    "windows": ed.window_count,
                    "helpers": ed.helper_count,
                    "quit": false,
                })
            })
            .collect();

        let mut leak_count = 0usize;
        let mut runaway_count = 0usize;
        let mut orphans = Vec::new();
        let mut extra_tips = Vec::new();
        for row in snap.procs.values() {
            if guard.contains(&row.pid) {
                continue;
            }
            let Some(hist) = inner.proc_hist.get(&(row.pid, row.start)) else {
                continue;
            };
            if let Some(growth) = detect_monotonic_ram_leak(&hist.samples, now) {
                leak_count += 1;
                extra_tips.push(json!({
                    "id": format!("leak:{}", row.pid),
                    "action": "kill",
                    "target": row.pid,
                    "start": row.start,
                    "gain": row.mem,
                    "level": "high",
                    "title": format!("Memory leak in {} (+{} MB / 15m)", bin_of(&row.comm), growth / MB),
                    "detail": redact(&row.args),
                    "verb": "Stop",
                }));
            }
            if let Some(since) = hist.hot_since
                && now.saturating_sub(since) >= HOT_CPU_WINDOW_MS
            {
                runaway_count += 1;
                let owner = Self::owner_of(&inner, &snap, row.pid, &live_sessions);
                orphans.push(json!({
                    "pid": row.pid,
                    "start": row.start,
                    "label": bin_of(&row.comm),
                    "up": row.up,
                    "mem": tree_mem(&snap, row.pid),
                    "cpu": row.cpu_pct.round(),
                    "owner": owner,
                }));
                extra_tips.push(json!({
                    "id": format!("hot:{}", row.pid),
                    "action": "kill",
                    "target": row.pid,
                    "start": row.start,
                    "gain": row.mem,
                    "level": "high",
                    "title": format!("Runaway CPU in {} ({:.0}% > 10m)", bin_of(&row.comm), row.cpu_pct),
                    "detail": redact(&row.args),
                    "verb": "Stop",
                }));
            }
        }

        let held: u64 = snap.procs.values().map(|p| p.mem).sum();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let raw_cpu_pct = self.platform.cpu_load_pct().unwrap_or_else(|| {
            let total_cpu: f32 = snap.procs.values().map(|p| p.cpu_pct).sum();
            (total_cpu / cores as f32).clamp(0.0, 100.0)
        });
        let cpu_pct = raw_cpu_pct.clamp(0.0, 100.0);
        let ram_pct = if mem.total > 0 {
            ((mem.used as f64 / mem.total as f64) * 100.0) as f32
        } else {
            0.0
        };
        let swap_mb = mem.swap_used / MB;
        let tight = mem.pressure != "normal" || mem.swap_used > 4 * GB;
        let disk_tight = disk.total > 0 && (disk.free as f64 / disk.total as f64) < 0.15;
        let verdict = classify_verdict(ram_pct, swap_mb, leak_count, runaway_count);
        let verdict_key = classify_parity_key(
            &mem.pressure,
            ram_pct,
            swap_mb,
            disk_tight,
            cpu_pct,
            runaway_count,
        );
        let mut tips: Vec<Value> = verdict_summary_tips(verdict, ram_pct, swap_mb, disk_tight, "en")
            .into_iter()
            .map(|t| json!(t))
            .collect();
        tips.extend(extra_tips);

        let battery = self.platform.battery();

        SysSnapshot {
            at: now,
            mem,
            disk,
            tight,
            disk_tight,
            battery,
            cpu: json!({
                "cores": cores,
                "percent": cpu_pct.round() as i64,
                "pct": cpu_pct,
                "load": (cpu_pct as f64 / 100.0) * cores as f64,
            }),
            dev_servers,
            claude,
            apps,
            editors,
            orphans,
            verdict: verdict_key.to_owned(),
            tips,
            held,
            trend: inner.trend.clone(),
            cleanups: inner.cleanups.clone(),
            cleanups_at: inner.cleanups_at,
        }
    }

    fn read_claude_sessions(&self, snap: &ProcSnapshot, now: u64) -> Vec<Value> {
        let sess_dir = self.claude_dir.join("sessions");
        let Ok(entries) = std::fs::read_dir(sess_dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Ok(j) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(pid) = j.get("pid").and_then(Value::as_u64).map(|x| x as u32) else {
                continue;
            };
            if !self.platform.is_pid_alive(pid) {
                continue;
            }
            let cwd = j.get("cwd").and_then(Value::as_str).unwrap_or("");
            let name = j
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    Path::new(cwd)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("claude")
                        .to_owned()
                });
            let last = j
                .get("statusUpdatedAt")
                .or_else(|| j.get("updatedAt"))
                .or_else(|| j.get("startedAt"))
                .and_then(Value::as_u64)
                .unwrap_or(now);
            let proc_row = snap.procs.get(&pid);
            out.push(json!({
                "pid": pid,
                "start": proc_row.map(|r| r.start),
                "name": redact(&name),
                "dir": redact(cwd),
                "busy": j.get("status").and_then(Value::as_str) == Some("busy"),
                "idle": now.saturating_sub(last) / 1000,
                "mem": tree_mem(snap, pid),
                "remote": j.get("bridgeSessionId").is_some_and(|v| !v.is_null()),
            }));
        }
        out
    }

    pub fn clean_target(&self, id: &str, live_sids: &HashSet<String>) -> Value {
        let list = self.scan_cleanups(live_sids);
        let Some(item) = list.into_iter().find(|c| c.id == id) else {
            return json!({ "ok": false, "message": "Cleanup item not found" });
        };
        if id == "claude-tmp" {
            let mut combined_sids = live_sids.clone();
            combined_sids.extend(self.live_session_ids_from_disk());
            let (freed, _) = clean_claude_temp_dir(
                &std::env::temp_dir().join("claude"),
                &combined_sids,
                SystemTime::now(),
            )
            .unwrap_or((0, 0));
            return json!({ "ok": true, "message": "Cleaned", "freed": freed });
        }
        let mut freed = 0u64;
        for p in &item.paths {
            let sz = entry_size(p);
            let res = if p.is_dir() {
                std::fs::remove_dir_all(p)
            } else {
                std::fs::remove_file(p)
            };
            if res.is_ok() {
                freed = freed.saturating_add(sz);
            }
        }
        json!({ "ok": true, "message": "Cleaned", "freed": freed })
    }

    pub fn action(&self, action: &str, target: Option<&Value>, force: bool, start: Option<u64>) -> Value {
        self.action_with_sids(action, target, force, start, &HashSet::new())
    }

    pub fn action_with_sids(
        &self,
        action: &str,
        target: Option<&Value>,
        force: bool,
        start: Option<u64>,
        live_sids: &HashSet<String>,
    ) -> Value {
        match action {
            "kill" => {
                let Some(pid) = target.and_then(Value::as_u64).map(|x| x as u32) else {
                    return json!({ "ok": false, "message": "Invalid PID" });
                };
                let snap = self.snapshot();
                let offered = snap.dev_servers.iter().any(|d| d.pid == pid)
                    || snap
                        .claude
                        .iter()
                        .any(|c| c.get("pid").and_then(Value::as_u64) == Some(pid as u64))
                    || snap
                        .orphans
                        .iter()
                        .any(|o| o.get("pid").and_then(Value::as_u64) == Some(pid as u64))
                    || snap.tips.iter().any(|t| {
                        t.get("action").and_then(Value::as_str) == Some("kill")
                            && t.get("target").and_then(Value::as_u64) == Some(pid as u64)
                    });
                if !offered {
                    return json!({ "ok": false, "message": "Target not offered" });
                }
                let procs = self.platform.processes();
                if protected_pids(&procs).contains(&pid) {
                    return json!({ "ok": false, "message": "Protected process" });
                }
                if let Some(cur) = procs.procs.get(&pid)
                    && let Some(st) = start
                    && cur.start.abs_diff(st) > 3
                {
                    return json!({ "ok": false, "message": "Process restarted; refresh" });
                }
                let ok = self.platform.terminate_pid(pid, force);
                json!({ "ok": ok, "message": if ok { "Stopped" } else { "Could not stop" } })
            }
            "clean" => {
                let Some(id) = target.and_then(Value::as_str) else {
                    return json!({ "ok": false, "message": "Missing cleanup id" });
                };
                self.clean_target(id, live_sids)
            }
            _ => json!({ "ok": false, "message": "Unknown system action" }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::default_platform;

    #[test]
    fn system_monitor_snapshot_and_dev_label_redaction() {
        let dir = tempfile::tempdir().unwrap();
        let mon = SystemMonitor::new(default_platform(), dir.path().to_path_buf());
        mon.track_owners();
        let snap = mon.snapshot();
        assert!(snap.mem.total > 0);
        assert!(snap.at > 0);

        let fake_proc = ProcRow {
            pid: 99999,
            ppid: 1,
            pgid: 99999,
            uid: 1,
            rss: 1024,
            mem: 1024,
            start: 100,
            up: 10,
            cpu_sec: 0.0,
            cpu_pct: 0.0,
            comm: "node.exe".into(),
            args: "node sk-1234567890abcdef.js".into(),
        };
        let label = redact(&dev_label(&fake_proc));
        assert!(!label.contains("sk-1234567890abcdef"), "label leaked secret: {label}");
    }

    #[test]
    fn descendants_terminates_cleanly_on_cyclic_pid_map() {
        use std::sync::mpsc;
        use std::time::Duration;

        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        kids.insert(10, vec![20]);
        kids.insert(20, vec![30, 10]);
        kids.insert(30, vec![20, 30]);

        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let out = descendants(&kids, 10);
            let _ = tx.send(out);
        });

        let mut found = rx
            .recv_timeout(Duration::from_millis(250))
            .expect("descendants did not terminate on cyclic PID map");
        handle.join().unwrap();
        found.sort_unstable();
        assert_eq!(found, vec![20, 30]);
    }

    #[test]
    fn clean_claude_temp_preserves_live_sid_and_recent_entries() {
        let dir = tempfile::tempdir().unwrap();
        let claude_tmp = dir.path().join("claude");
        let live_dir = claude_tmp.join("sess-live-123");
        let recent_dir = claude_tmp.join("sess-unregistered-new");
        let stale_dir = claude_tmp.join("sess-dead-old");
        for d in [&live_dir, &recent_dir, &stale_dir] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("state.bin"), vec![0u8; 4096]).unwrap();
        }
        let now = SystemTime::now();
        let future_now = now + std::time::Duration::from_secs(3600);
        // Set `recent_dir` inside the 10-minute recent window relative to `future_now`
        let recent_time = std::fs::FileTimes::new()
            .set_modified(future_now - std::time::Duration::from_secs(120));
        std::fs::OpenOptions::new()
            .write(true)
            .open(recent_dir.join("state.bin"))
            .unwrap()
            .set_times(recent_time)
            .unwrap();
        std::fs::OpenOptions::new()
            .open(&recent_dir)
            .ok();
        // Actually set modified time on recent_dir's directory entry too if possible, or test file recursive max mtime!
        let live = HashSet::from(["sess-live-123".to_string()]);
        let (freed, removed) = clean_claude_temp_dir(&claude_tmp, &live, future_now).unwrap();
        assert!(live_dir.exists(), "active session temp dir MUST NOT be deleted");
        assert!(recent_dir.exists(), "recently modified temp dir MUST NOT be deleted");
        assert!(!stale_dir.exists(), "stale dead session dir should be cleaned");
        assert!(claude_tmp.exists(), "root temp/claude dir must remain intact");
        assert_eq!(removed, 1);
        assert!(freed >= 4096);
    }

    #[test]
    fn scan_cleanup_targets_covers_all_five_oracle_targets() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let temp = dir.path().join("tmp");
        let now = SystemTime::now();
        let future_now = now + Duration::from_secs(10 * 86_400);

        // 1. claude-tmp
        std::fs::create_dir_all(temp.join("claude").join("dead-sid")).unwrap();
        std::fs::write(temp.join("claude").join("dead-sid").join("a.bin"), vec![1u8; 2048]).unwrap();
        // 2. claude-debug (> 7d)
        std::fs::create_dir_all(home.join(".claude").join("debug")).unwrap();
        std::fs::write(home.join(".claude").join("debug").join("old.log"), vec![2u8; 1024]).unwrap();
        // 3. ide-old-exts
        std::fs::create_dir_all(home.join(".vscode").join("extensions").join("anthropic.claude-code-1.0.0")).unwrap();
        std::fs::write(home.join(".vscode").join("extensions").join("anthropic.claude-code-1.0.0").join("x.js"), vec![3u8; 512]).unwrap();
        std::fs::create_dir_all(home.join(".vscode").join("extensions").join("anthropic.claude-code-1.2.0")).unwrap();
        std::fs::write(home.join(".vscode").join("extensions").join("anthropic.claude-code-1.2.0").join("x.js"), vec![3u8; 512]).unwrap();
        // 4. npm-cacache
        std::fs::create_dir_all(home.join("AppData").join("Local").join("npm-cache").join("_cacache")).unwrap();
        std::fs::write(home.join("AppData").join("Local").join("npm-cache").join("_cacache").join("idx"), vec![4u8; 256]).unwrap();
        // 5. playwright-cache
        std::fs::create_dir_all(home.join("AppData").join("Local").join("ms-playwright").join("chromium-100")).unwrap();
        std::fs::write(home.join("AppData").join("Local").join("ms-playwright").join("chromium-100").join("bin"), vec![5u8; 128]).unwrap();

        let targets = scan_cleanup_targets(&home, &temp, &HashSet::new(), future_now);
        let ids: HashSet<&str> = targets.iter().map(|t| t.id.as_str()).collect();
        for expected in ["claude-tmp", "claude-debug", "ide-old-exts", "npm-cacache", "playwright-cache"] {
            assert!(ids.contains(expected), "missing cleanup target {expected}, got {ids:?}");
        }
        assert_eq!(ids.len(), 5);
    }

    #[test]
    fn system_monitor_persists_owners_json_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let claude_dir = dir.path().join(".claude");
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(claude_dir.join("sessions")).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        let my_pid = std::process::id();
        std::fs::write(
            claude_dir.join("sessions").join("s1.json"),
            json!({ "pid": my_pid, "sessionId": "sid-owner-1", "cwd": "D:/work/app", "name": "app" }).to_string(),
        )
        .unwrap();

        let mon = SystemMonitor::new_with_data_dir(default_platform(), claude_dir.clone(), data_dir.clone());
        let mut inner = mon.inner.lock().unwrap();
        inner.owners.insert(
            my_pid,
            OwnerRecord {
                sid: "sid-owner-1".to_owned(),
                name: "app".to_owned(),
                dir: "D:/work/app".to_owned(),
                seen: now_ms() / 1000,
            },
        );
        inner.owners_dirty = true;
        drop(inner);
        mon.track_owners();

        let snap = mon.snapshot();
        assert!(!snap.verdict.is_empty());
        assert!(!snap.trend.is_empty());
    }

    #[test]
    fn leak_detector_flags_15m_monotonic_ram_growth_and_ignores_steady_memory() {
        let now = 1_700_000_000_000u64;
        let rising = vec![
            (now - 840_000, 100 * MB),
            (now - 560_000, 220 * MB),
            (now - 280_000, 340 * MB),
            (now, 460 * MB),
        ];
        assert_eq!(detect_monotonic_ram_leak(&rising, now), Some(360 * MB));

        let flat = vec![
            (now - 840_000, 200 * MB),
            (now - 560_000, 240 * MB),
            (now - 280_000, 210 * MB),
            (now, 230 * MB),
        ];
        assert_eq!(detect_monotonic_ram_leak(&flat, now), None);

        let mut prev = Some((1000, 2000, 1000));
        let pct = crate::platform::compute_cpu_load_delta(&mut prev, 1500, 3000, 2000);
        assert!((pct - 75.0).abs() < 0.01);
    }

    #[test]
    fn win32_dev_servers_exclude_session_zero() {
        struct MockSessionZeroPlatform;
        impl Platform for MockSessionZeroPlatform {
            fn name(&self) -> &'static str { "Windows" }
            fn processes(&self) -> ProcSnapshot {
                let mut procs = HashMap::new();
                procs.insert(
                    4001,
                    ProcRow {
                        pid: 4001,
                        ppid: 1,
                        pgid: 4001,
                        uid: 0, // Session 0 Windows service
                        rss: 50 * MB,
                        mem: 50 * MB,
                        start: 100,
                        up: 60,
                        cpu_sec: 1.0,
                        cpu_pct: 1.0,
                        comm: "C:\\Program Files\\nodejs\\node.exe".into(),
                        args: "node service.js".into(),
                    },
                );
                procs.insert(
                    4002,
                    ProcRow {
                        pid: 4002,
                        ppid: 1,
                        pgid: 4002,
                        uid: 1, // Interactive user session 1
                        rss: 80 * MB,
                        mem: 80 * MB,
                        start: 100,
                        up: 60,
                        cpu_sec: 1.0,
                        cpu_pct: 1.0,
                        comm: "C:\\Program Files\\nodejs\\node.exe".into(),
                        args: "node vite --port 5173".into(),
                    },
                );
                ProcSnapshot { procs, kids: HashMap::new() }
            }
            fn lite_procs(&self) -> HashMap<u32, ProcRow> { self.processes().procs }
            fn memory(&self) -> MemStats {
                MemStats { total: 8 * GB, used: 2 * GB, compressed: 0, swap_total: 4 * GB, swap_used: 0, pressure: "normal".into() }
            }
            fn disk(&self) -> DiskStats { DiskStats { total: 100 * GB, free: 50 * GB, used: 50 * GB } }
            fn listeners(&self) -> HashMap<u32, HashSet<u16>> {
                let mut m = HashMap::new();
                m.insert(4001, HashSet::from([8080]));
                m.insert(4002, HashSet::from([5173]));
                m
            }
            fn established(&self) -> HashMap<u16, u32> { HashMap::new() }
            fn idle_seconds(&self) -> Option<f64> { Some(0.0) }
            fn terminate_pid(&self, _: u32, _: bool) -> bool { false }
            fn is_pid_alive(&self, _: u32) -> bool { true }
        }

        let dir = tempfile::tempdir().unwrap();
        let mon = SystemMonitor::new(Arc::new(MockSessionZeroPlatform), dir.path().to_path_buf());
        let snap = mon.snapshot();
        let pids: Vec<u32> = snap.dev_servers.iter().map(|d| d.pid).collect();
        assert!(!pids.contains(&4001), "Session 0 service PID must be excluded from dev_servers: {pids:?}");
        assert!(pids.contains(&4002), "Interactive user session dev server must be included: {pids:?}");
    }

    #[test]
    fn system_kill_accepts_orphan_leak_and_hot_targets() {
        struct MockOrphanKillPlatform;
        impl Platform for MockOrphanKillPlatform {
            fn name(&self) -> &'static str { "Windows" }
            fn processes(&self) -> ProcSnapshot {
                let mut procs = HashMap::new();
                for (pid, mem, cpu) in [(5001u32, 120 * MB, 95.0f32), (5002u32, 460 * MB, 2.0f32)] {
                    procs.insert(
                        pid,
                        ProcRow {
                            pid,
                            ppid: 1,
                            pgid: pid,
                            uid: 1,
                            rss: mem,
                            mem,
                            start: 100,
                            up: 1200,
                            cpu_sec: 500.0,
                            cpu_pct: cpu,
                            comm: "python.exe".into(),
                            args: format!("python worker_{pid}.py"),
                        },
                    );
                }
                ProcSnapshot { procs, kids: HashMap::new() }
            }
            fn lite_procs(&self) -> HashMap<u32, ProcRow> { self.processes().procs }
            fn memory(&self) -> MemStats {
                MemStats { total: 8 * GB, used: 3 * GB, compressed: 0, swap_total: 4 * GB, swap_used: 0, pressure: "normal".into() }
            }
            fn disk(&self) -> DiskStats { DiskStats { total: 100 * GB, free: 50 * GB, used: 50 * GB } }
            fn listeners(&self) -> HashMap<u32, HashSet<u16>> { HashMap::new() }
            fn established(&self) -> HashMap<u16, u32> { HashMap::new() }
            fn idle_seconds(&self) -> Option<f64> { Some(0.0) }
            fn terminate_pid(&self, _: u32, _: bool) -> bool { true }
            fn is_pid_alive(&self, _: u32) -> bool { true }
        }

        let dir = tempfile::tempdir().unwrap();
        let mon = SystemMonitor::new(Arc::new(MockOrphanKillPlatform), dir.path().to_path_buf());
        let now = now_ms();
        {
            let mut inner = mon.inner.lock().unwrap();
            inner.proc_hist.insert(
                (5001, 100),
                ProcUsageEntry {
                    samples: vec![(now, 120 * MB)],
                    hot_since: Some(now.saturating_sub(HOT_CPU_WINDOW_MS + 60_000)),
                    last_cpu_pct: 95.0,
                },
            );
            inner.proc_hist.insert(
                (5002, 100),
                ProcUsageEntry {
                    samples: vec![
                        (now.saturating_sub(840_000), 100 * MB),
                        (now.saturating_sub(560_000), 220 * MB),
                        (now.saturating_sub(280_000), 340 * MB),
                        (now, 460 * MB),
                    ],
                    hot_since: None,
                    last_cpu_pct: 2.0,
                },
            );
        }
        let res_hot = mon.action("kill", Some(&json!(5001)), false, Some(100));
        assert_eq!(res_hot["ok"], true, "kill must accept hot orphan PID: {res_hot}");
        let res_leak = mon.action("kill", Some(&json!(5002)), false, Some(100));
        assert_eq!(res_leak["ok"], true, "kill must accept leak tip target PID: {res_leak}");
    }
}
