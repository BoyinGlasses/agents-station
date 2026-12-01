use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const GIT_CMD_TIMEOUT: Duration = Duration::from_secs(3);
const GIT_CACHE_CAP: usize = 256;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoInfo {
    pub root: String,
    pub name: String,
    pub branch: String,
    pub dirty: usize,
    pub ahead: u32,
    pub head: String,
    pub upstream: String,
    pub ci: Option<String>,
    #[serde(rename = "ciName")]
    pub ci_name: String,
    #[serde(rename = "ciUrl")]
    pub ci_url: String,
    pub born: Option<String>,
}

fn run_git(args: &[&str], cwd: &Path) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().ok()?;
    let stdout_pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(out) = stdout_pipe {
            let _ = out.take(2 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + GIT_CMD_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader.join().unwrap_or_default();
    let st = status?;
    if !st.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn insert_capped<V>(map: &mut HashMap<String, V>, key: String, val: V) {
    if !map.contains_key(&key)
        && map.len() >= GIT_CACHE_CAP
        && let Some(evict) = map.keys().next().cloned()
    {
        map.remove(&evict);
    }
    map.insert(key, val);
}

fn build_repo_info(rpath: &Path, root: &str, prev: Option<&RepoInfo>) -> Option<RepoInfo> {
    let status = run_git(
        &["status", "--porcelain=v1", "--branch", "--untracked-files=normal"],
        rpath,
    )?;
    let lines: Vec<&str> = status.lines().filter(|l| !l.is_empty()).collect();
    let branch = lines
        .first()
        .copied()
        .unwrap_or("")
        .trim_start_matches("## ")
        .trim_start_matches("No commits yet on ")
        .split("...")
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    let dirty = lines.len().saturating_sub(1);
    let head = run_git(&["rev-parse", "HEAD"], rpath)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let upstream = run_git(&["rev-parse", "@{u}"], rpath)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let ahead = run_git(&["rev-list", "--count", "@{u}..HEAD"], rpath)
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let name = rpath
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(root)
        .to_owned();

    Some(RepoInfo {
        root: root.to_owned(),
        name,
        branch,
        dirty,
        ahead,
        head,
        upstream,
        ci: prev.and_then(|p| p.ci.clone()),
        ci_name: prev.map(|p| p.ci_name.clone()).unwrap_or_default(),
        ci_url: prev.map(|p| p.ci_url.clone()).unwrap_or_default(),
        born: prev.and_then(|p| p.born.clone()),
    })
}

pub struct GitTracker {
    roots: HashMap<String, String>,
    repos: HashMap<String, RepoInfo>,
}

impl Default for GitTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl GitTracker {
    pub fn new() -> Self {
        Self {
            roots: HashMap::new(),
            repos: HashMap::new(),
        }
    }

    pub fn root_of(&mut self, cwd: &str) -> String {
        if cwd.is_empty() {
            return String::new();
        }
        if let Some(cached) = self.roots.get(cwd) {
            return cached.clone();
        }
        let root = run_git(&["rev-parse", "--show-toplevel"], Path::new(cwd))
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if !root.is_empty() {
            insert_capped(&mut self.roots, cwd.to_owned(), root.clone());
        }
        root
    }

    pub fn poll_cwd(&mut self, cwd: &str) -> Option<RepoInfo> {
        let root = self.root_of(cwd);
        if root.is_empty() {
            return None;
        }
        let info = build_repo_info(Path::new(&root), &root, self.repos.get(&root))?;
        insert_capped(&mut self.repos, root, info.clone());
        Some(info)
    }

    /// Resolves and updates repository state without holding the `GitTracker` mutex across
    /// `git` subprocess spawns, preventing async worker stalls when git hangs on slow repos.
    pub fn poll_cwd_unlocked(tracker: &Mutex<GitTracker>, cwd: &str) -> Option<RepoInfo> {
        if cwd.is_empty() {
            return None;
        }
        let cached_root = {
            let guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
            guard.roots.get(cwd).cloned()
        };
        let root = match cached_root {
            Some(r) => r,
            None => {
                let r = run_git(&["rev-parse", "--show-toplevel"], Path::new(cwd))
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                if r.is_empty() {
                    return None;
                }
                let mut guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
                insert_capped(&mut guard.roots, cwd.to_owned(), r.clone());
                r
            }
        };
        let prev = {
            let guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
            guard.repos.get(&root).cloned()
        };
        let info = build_repo_info(Path::new(&root), &root, prev.as_ref())?;
        let mut guard = tracker.lock().unwrap_or_else(|e| e.into_inner());
        let mut merged = info;
        if let Some(latest_prev) = guard.repos.get(&root) {
            if merged.ci.is_none() {
                merged.ci = latest_prev.ci.clone();
            }
            if merged.ci_name.is_empty() {
                merged.ci_name = latest_prev.ci_name.clone();
            }
            if merged.ci_url.is_empty() {
                merged.ci_url = latest_prev.ci_url.clone();
            }
            if merged.born.is_none() {
                merged.born = latest_prev.born.clone();
            }
        }
        insert_capped(&mut guard.repos, root, merged.clone());
        Some(merged)
    }

    pub fn repo_of(&self, cwd: &str) -> Option<&RepoInfo> {
        let root = self.roots.get(cwd)?;
        self.repos.get(root)
    }

    pub fn all_repos(&self) -> Vec<RepoInfo> {
        self.repos.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_tracker_reads_current_workspace_repo() {
        let mut gt = GitTracker::new();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let info = gt.poll_cwd(root.to_str().unwrap()).expect("workspace is a git repo");
        assert!(!info.branch.is_empty());
        assert!(!info.head.is_empty());
    }

    #[test]
    fn git_tracker_does_not_cache_missing_dir_errors() {
        let mut gt = GitTracker::new();
        assert_eq!(gt.root_of("Z:/definitely-missing-git-dir-999"), "");
        assert!(gt.roots.is_empty(), "failed git lookup must not pollute root cache");
    }
}
