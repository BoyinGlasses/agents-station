use crate::platform::{DiskStats, MemStats, Platform, ProcRow, ProcSnapshot};
use crate::redact::redact;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const GB: u64 = 1024 * 1024 * 1024;
const PORT_SEEN_MAX: usize = 1024;
const TREND_MAX: usize = 31;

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
    pub conns: u32,
    pub idle: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendPoint {
    pub t: u64,
    pub used: u64,
    pub total: u64,
    pub swap: u64,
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
    pub battery: Option<Value>,
    pub cpu: Value,
    #[serde(rename = "devServers")]
    pub dev_servers: Vec<DevServerRow>,
    pub claude: Vec<Value>,
    pub apps: Vec<Value>,
    pub orphans: Vec<Value>,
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
}

pub struct SystemMonitor {
    platform: Arc<dyn Platform>,
    claude_dir: PathBuf,
    inner: Mutex<MonitorInner>,
}

impl SystemMonitor {
    pub fn new(platform: Arc<dyn Platform>, claude_dir: PathBuf) -> Self {
        Self {
            platform,
            claude_dir,
            inner: Mutex::new(MonitorInner {
                port_seen: HashMap::new(),
                trend: Vec::new(),
                cleanups: Vec::new(),
                cleanups_at: 0,
                started_at: now_ms(),
            }),
        }
    }

    pub fn platform(&self) -> &Arc<dyn Platform> {
        &self.platform
    }

    pub fn track_owners(&self) {
        let est = self.platform.established();
        let now = now_ms();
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
        let mem = self.platform.memory();
        inner.trend.push(TrendPoint {
            t: now,
            used: mem.used,
            total: mem.total,
            swap: mem.swap_used,
        });
        if inner.trend.len() > TREND_MAX {
            let drain = inner.trend.len() - TREND_MAX;
            inner.trend.drain(..drain);
        }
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
            if guard.contains(pid) {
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
                Some(DevServerRow {
                    pid: root,
                    start: r.start,
                    label: redact(&dev_label(p)),
                    ports: sorted_ports,
                    dir: String::new(),
                    up: r.up,
                    cpu: tree_cpu(&snap, root).round() as i64,
                    mem: tree_mem(&snap, root),
                    conns,
                    idle,
                })
            })
            .collect();
        dev_servers.sort_by(|a, b| b.mem.cmp(&a.mem));

        let claude = self.read_claude_sessions(&snap, now);
        let held: u64 = snap.procs.values().map(|p| p.mem).sum();
        let total_cpu: f32 = snap.procs.values().map(|p| p.cpu_pct).sum();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let tight = mem.pressure != "normal" || mem.swap_used > 4 * GB;
        let disk_tight = disk.total > 0 && (disk.free as f64 / disk.total as f64) < 0.15;

        SysSnapshot {
            at: now,
            mem,
            disk,
            tight,
            disk_tight,
            battery: None,
            cpu: json!({
                "cores": cores,
                "percent": ((total_cpu / cores as f32).round() as i64).clamp(0, 100),
                "load": 0.0,
            }),
            dev_servers,
            claude,
            apps: Vec::new(),
            orphans: Vec::new(),
            tips: Vec::new(),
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
                        .any(|c| c.get("pid").and_then(Value::as_u64) == Some(pid as u64));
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
    }
}
