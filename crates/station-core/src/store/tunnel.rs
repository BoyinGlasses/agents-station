use crate::http::{AppState, start_tunnel_http_server};
use regex::Regex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::watch;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Maximum bytes retained per stderr/stdout line from `cloudflared` before discarding until `\n`.
pub const MAX_LINE_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TunnelSnapshot {
    pub state: String,
    pub url: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub error: Option<String>,
}

struct TunnelInner {
    generation: u64,
    revoke_restarts: u32,
    state: String,
    url: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    error: Option<String>,
    server_shutdown: Option<watch::Sender<bool>>,
    child: Option<Child>,
}

impl TunnelInner {
    fn new() -> Self {
        Self {
            generation: 0,
            revoke_restarts: 0,
            state: "off".to_owned(),
            url: None,
            host: None,
            port: None,
            error: None,
            server_shutdown: None,
            child: None,
        }
    }

    fn snapshot(&self) -> TunnelSnapshot {
        TunnelSnapshot {
            state: self.state.clone(),
            url: self.url.clone(),
            host: self.host.clone(),
            port: self.port,
            error: self.error.clone(),
        }
    }

    fn teardown_locked(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
        }
        if let Some(tx) = self.server_shutdown.take() {
            let _ = tx.send(true);
        }
    }
}

/// Reads a single newline-delimited line while retaining at most `max_bytes`.
/// Any excess bytes before `\n` (or EOF) are streamed and discarded without growing `buf`.
pub async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<Option<String>> {
    buf.clear();
    let mut saw_any = false;
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            if !saw_any {
                return Ok(None);
            }
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return Ok(Some(String::from_utf8_lossy(buf).into_owned()));
        }
        saw_any = true;
        if let Some(nl) = chunk.iter().position(|&b| b == b'\n') {
            let take = nl.min(max_bytes.saturating_sub(buf.len()));
            buf.extend_from_slice(&chunk[..take]);
            reader.consume(nl + 1);
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return Ok(Some(String::from_utf8_lossy(buf).into_owned()));
        }
        let take = chunk.len().min(max_bytes.saturating_sub(buf.len()));
        buf.extend_from_slice(&chunk[..take]);
        let n = chunk.len();
        reader.consume(n);
    }
}

/// Extracts a Cloudflare Quick Tunnel URL (`https://<slug>.trycloudflare.com`) from `cloudflared` output.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    use sha2::{Digest, Sha256};

    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let digest = Sha256::digest(bytes);
    let mut actual = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut actual, "{b:02x}");
    }
    crate::auth::constant_time_eq(&actual, &expected)
}

pub async fn download_and_verify_cloudflared(
    dest: &Path,
    url: &str,
    expected_sha256: &str,
) -> anyhow::Result<PathBuf> {
    let resp = reqwest::Client::new()
        .get(url)
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await?
        .error_for_status()?;
    let bytes = resp.bytes().await?;
    if !verify_sha256(&bytes, expected_sha256) {
        anyhow::bail!("cloudflared SHA-256 checksum mismatch");
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::atomic::write_bytes_atomic(dest, &bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(dest.to_path_buf())
}

pub fn parse_trycloudflare_url(line: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"https://[a-z0-9-]+\.trycloudflare\.com").expect("valid trycloudflare regex")
    });
    re.find(line).map(|m| m.as_str().to_owned())
}

pub fn extract_https_host(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    parsed.host_str().map(|h| h.to_ascii_lowercase())
}

fn resolve_cloudflared_bin(data_dir: &Path) -> PathBuf {
    if let Ok(cmd) = std::env::var("OFFICE_TUNNEL_CMD") {
        let trimmed = cmd.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let bundled = data_dir
        .join("bin")
        .join(if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" });
    if bundled.is_file() {
        return bundled;
    }
    PathBuf::from(if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" })
}

pub async fn ensure_cloudflared_bin(data_dir: &Path) -> PathBuf {
    let bin = resolve_cloudflared_bin(data_dir);
    if bin.is_file() {
        return bin;
    }
    if let (Ok(url), Ok(sha)) = (
        std::env::var("OFFICE_CLOUDFLARED_URL"),
        std::env::var("OFFICE_CLOUDFLARED_SHA256"),
    ) {
        let dest = data_dir
            .join("bin")
            .join(if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" });
        if let Ok(path) = download_and_verify_cloudflared(&dest, &url, &sha).await {
            return path;
        }
    }
    bin
}

pub fn is_tunnel_registered_line(line: &str) -> bool {
    line.contains("Registered tunnel connection")
}

pub fn is_tunnel_revoked_line(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    low.contains("tunnel not found") || low.contains("failed to serve quic connection") && low.contains("not found")
}

pub fn named_tunnel_run_args(data_dir: &Path, domain: &str, origin_url: &str) -> Vec<String> {
    let creds = data_dir.join("cloudflared-creds.json");
    let mut args = vec![
        "tunnel".to_owned(),
        "--no-autoupdate".to_owned(),
        "run".to_owned(),
        "--url".to_owned(),
        origin_url.to_owned(),
    ];
    if creds.is_file() {
        args.push("--credentials-file".to_owned());
        args.push(creds.to_string_lossy().into_owned());
    }
    args.push(domain.to_owned());
    args
}

pub async fn setup_named_tunnel(data_dir: &Path, domain: &str) -> anyhow::Result<Vec<String>> {
    let bin = ensure_cloudflared_bin(data_dir).await;
    let tunnel_name = format!(
        "agents-station-{}",
        domain.replace('.', "-").chars().take(32).collect::<String>()
    );
    let mut steps = Vec::new();
    for argv in [
        vec!["tunnel".to_owned(), "login".to_owned()],
        vec!["tunnel".to_owned(), "create".to_owned(), tunnel_name.clone()],
        vec![
            "tunnel".to_owned(),
            "route".to_owned(),
            "dns".to_owned(),
            tunnel_name,
            domain.to_owned(),
        ],
    ] {
        let mut cmd = Command::new(&bin);
        cmd.args(&argv)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().await?;
        steps.push(format!("{} -> {}", argv.join(" "), out.status));
    }
    Ok(steps)
}

async fn notify_push_tunnel_url(state: &Arc<AppState>, url: &str) {
    let deliveries = {
        let push = state.push.lock().unwrap_or_else(|e| e.into_inner());
        let msg = crate::store::push::PushMessage {
            title: "Agents Station · Tunnel Ready".to_owned(),
            body: format!("New remote URL: {url}"),
            url: format!("{url}/phone"),
            tag: Some("tunnel-url".to_owned()),
            urgent: false,
        };
        push.prepare_deliveries(&msg, crate::state::sessions::now_ms() / 1000)
    };
    if deliveries.is_empty() {
        return;
    }
    let dead = crate::store::push::deliver_prepared(deliveries).await;
    if !dead.is_empty() {
        let mut push = state.push.lock().unwrap_or_else(|e| e.into_inner());
        for ep in dead {
            push.remove(&ep);
        }
    }
}

/// Manages a `cloudflared` quick-tunnel subprocess paired with a dedicated ephemeral `127.0.0.1:0`
/// Axum listener carrying `ViaTunnel(true)`.
///
/// Lifecycle note: while running, the ephemeral listener holds an `Arc<AppState>`. Calling
/// [`TunnelManager::stop`] (invoked on `start_http_server` shutdown) or detecting `cloudflared`
/// exit in the monitor task both fire `server_shutdown`, tearing down both the child and the
/// listener cleanly so `AppState` is never kept alive by a reference cycle.
pub struct TunnelManager {
    data_dir: PathBuf,
    inner: Arc<Mutex<TunnelInner>>,
}

impl TunnelManager {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            inner: Arc::new(Mutex::new(TunnelInner::new())),
        }
    }

    pub fn active_host(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host
            .clone()
    }

    pub fn snapshot(&self) -> TunnelSnapshot {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot()
    }

    pub fn start<'a>(
        &'a self,
        state: Arc<AppState>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = TunnelSnapshot> + Send + 'a>> {
        Box::pin(self.start_inner(state, None, true, false, None))
    }

    pub async fn start_with_command(
        &self,
        state: Arc<AppState>,
        cmd_override: Option<(PathBuf, Vec<String>)>,
    ) -> TunnelSnapshot {
        let allow_auto = cmd_override.is_none();
        self.start_inner(state, cmd_override, allow_auto, false, None)
            .await
    }

    fn restart_after_revoke<'a>(
        &'a self,
        state: Arc<AppState>,
        expected_gen: u64,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = TunnelSnapshot> + Send + 'a>> {
        Box::pin(self.start_inner(state, None, true, true, Some(expected_gen)))
    }

    async fn start_inner(
        &self,
        state: Arc<AppState>,
        cmd_override: Option<(PathBuf, Vec<String>)>,
        auto_restart_on_revoke: bool,
        from_revoke: bool,
        expected_gen: Option<u64>,
    ) -> TunnelSnapshot {
        // Reserve `"starting"` and a fresh monotonic generation BEFORE any `.await` so
        // concurrent `start()` calls coalesce and interleaved `stop()` calls invalidate us.
        let my_gen = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(eg) = expected_gen
                && guard.generation != eg
            {
                return guard.snapshot();
            }
            if matches!(guard.state.as_str(), "starting" | "on") {
                return guard.snapshot();
            }
            guard.teardown_locked();
            if !from_revoke {
                guard.revoke_restarts = 0;
            }
            guard.generation = guard.generation.wrapping_add(1);
            guard.state = "starting".to_owned();
            guard.url = None;
            guard.host = None;
            guard.port = None;
            guard.error = None;
            guard.generation
        };

        let state_weak = Arc::downgrade(&state);
        let named_domain = if cmd_override.is_none() {
            state
                .prefs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get("tunnelDomain")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        } else {
            None
        };

        let handle = match start_tunnel_http_server(state, 0).await {
            Ok(h) => h,
            Err(err) => {
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.generation == my_gen {
                    guard.teardown_locked();
                    guard.state = "error".to_owned();
                    guard.url = None;
                    guard.host = None;
                    guard.port = None;
                    guard.error = Some(format!("failed to bind tunnel listener: {err}"));
                }
                return guard.snapshot();
            }
        };

        // Re-check generation after awaiting bind: abort immediately if `stop()` intervened.
        {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.generation != my_gen {
                let _ = handle.shutdown.send(true);
                return guard.snapshot();
            }
        }

        let port = handle.addr.port();
        let origin_url = format!("http://127.0.0.1:{port}");
        let (bin, args) = match cmd_override {
            Some((b, a)) => (
                b,
                a.into_iter()
                    .map(|arg| arg.replace("{url}", &origin_url))
                    .collect::<Vec<_>>(),
            ),
            None => {
                let bin = ensure_cloudflared_bin(&self.data_dir).await;
                let args = if let Some(ref domain) = named_domain {
                    named_tunnel_run_args(&self.data_dir, domain, &origin_url)
                } else {
                    vec![
                        "tunnel".to_owned(),
                        "--no-autoupdate".to_owned(),
                        "--url".to_owned(),
                        origin_url,
                    ]
                };
                (bin, args)
            }
        };

        let mut cmd = Command::new(&bin);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                let _ = handle.shutdown.send(true);
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.generation == my_gen {
                    guard.teardown_locked();
                    guard.state = "error".to_owned();
                    guard.url = None;
                    guard.host = None;
                    guard.port = None;
                    let msg = if err.kind() == std::io::ErrorKind::NotFound {
                        "cloudflared not found — install with 'winget install Cloudflare.cloudflared' or place cloudflared.exe in data/bin/".to_owned()
                    } else {
                        format!("failed to spawn cloudflared: {err}")
                    };
                    guard.error = Some(msg);
                }
                return guard.snapshot();
            }
        };

        let stderr = child.stderr.take();
        let stdout = child.stdout.take();

        let snap = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.generation != my_gen {
                // `stop()` raced during spawn: kill child and tear down listener immediately.
                let _ = child.start_kill();
                let _ = handle.shutdown.send(true);
                return guard.snapshot();
            }
            guard.port = Some(port);
            guard.server_shutdown = Some(handle.shutdown);
            guard.child = Some(child);
            if let Some(ref domain) = named_domain {
                guard.url = Some(format!("https://{domain}"));
                guard.host = Some(domain.clone());
            }
            guard.snapshot()
        };

        if let Some(err_pipe) = stderr {
            let inner = Arc::clone(&self.inner);
            let st_weak = state_weak.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_pipe);
                let mut buf = Vec::with_capacity(256);
                let mut registered = false;
                let mut registered_at: Option<std::time::Instant> = None;
                let mut revoked = false;
                while let Ok(Some(line)) = read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES).await {
                    if is_tunnel_registered_line(&line) {
                        registered = true;
                        if registered_at.is_none() {
                            registered_at = Some(std::time::Instant::now());
                        }
                        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.generation == my_gen && guard.url.is_some() {
                            guard.state = "on".to_owned();
                            guard.error = None;
                        }
                    }
                    if let Some(url) = parse_trycloudflare_url(&line)
                        && let Some(host) = extract_https_host(&url)
                    {
                        let changed = {
                            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                            if guard.generation == my_gen {
                                let is_new = guard.url.as_deref() != Some(url.as_str());
                                guard.url = Some(url.clone());
                                guard.host = Some(host);
                                guard.state = "on".to_owned();
                                guard.error = None;
                                is_new
                            } else {
                                false
                            }
                        };
                        if changed && let Some(st) = st_weak.upgrade() {
                            let url_push = url.clone();
                            tokio::spawn(async move {
                                notify_push_tunnel_url(&st, &url_push).await;
                            });
                        }
                    }
                    if registered && is_tunnel_revoked_line(&line) {
                        revoked = true;
                        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.generation == my_gen {
                            guard.teardown_locked();
                            guard.state = "error".to_owned();
                            guard.url = None;
                            guard.host = None;
                            guard.port = None;
                            guard.error = Some("Tunnel not found (revoked)".to_owned());
                        }
                        break;
                    }
                }
                if revoked {
                    let restart_delay = if auto_restart_on_revoke {
                        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                        apply_revoke_backoff(
                            &mut guard,
                            my_gen,
                            registered_at,
                            std::time::Instant::now(),
                        )
                    } else {
                        None
                    };
                    if let (Some(delay), Some(st)) = (restart_delay, st_weak.upgrade()) {
                        tokio::spawn(async move {
                            tokio::time::sleep(delay).await;
                            {
                                let guard = st.tunnel.inner.lock().unwrap_or_else(|e| e.into_inner());
                                if guard.generation != my_gen {
                                    return;
                                }
                            }
                            let _ = st.tunnel.restart_after_revoke(Arc::clone(&st), my_gen).await;
                        });
                    }
                    return;
                }
                // Child exited (stderr EOF): tear down child + fire `server_shutdown` immediately
                // so the ephemeral Axum listener drops its `Arc<AppState>` without lingering.
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.generation == my_gen && matches!(guard.state.as_str(), "starting" | "on") {
                    let msg = if guard.url.is_none() {
                        "cloudflared exited before publishing tunnel URL"
                    } else {
                        "cloudflared exited"
                    };
                    guard.teardown_locked();
                    guard.state = "error".to_owned();
                    guard.url = None;
                    guard.host = None;
                    guard.port = None;
                    guard.error = Some(msg.to_owned());
                }
            });
        } else {
            // Defensive fallback if stderr was unavailable: tear down listener so it cannot linger.
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.generation == my_gen {
                guard.teardown_locked();
                guard.state = "error".to_owned();
                guard.port = None;
                guard.error = Some("cloudflared stderr unavailable".to_owned());
                return guard.snapshot();
            }
        }

        if let Some(out_pipe) = stdout {
            let inner = Arc::clone(&self.inner);
            tokio::spawn(async move {
                let mut reader = BufReader::new(out_pipe);
                let mut buf = Vec::with_capacity(256);
                while let Ok(Some(line)) = read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES).await {
                    if let Some(url) = parse_trycloudflare_url(&line)
                        && let Some(host) = extract_https_host(&url)
                    {
                        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.generation == my_gen {
                            guard.url = Some(url);
                            guard.host = Some(host);
                            guard.state = "on".to_owned();
                            guard.error = None;
                        }
                    }
                }
            });
        }

        snap
    }

    pub fn stop(&self) -> TunnelSnapshot {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.generation = guard.generation.wrapping_add(1);
        guard.revoke_restarts = 0;
        guard.teardown_locked();
        guard.state = "off".to_owned();
        guard.url = None;
        guard.host = None;
        guard.port = None;
        guard.error = None;
        guard.snapshot()
    }
}

impl Drop for TunnelManager {
    fn drop(&mut self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.generation = guard.generation.wrapping_add(1);
        guard.teardown_locked();
    }
}

fn should_reset_revoke_counter(
    registered_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> bool {
    registered_at
        .is_some_and(|t| now.saturating_duration_since(t) >= std::time::Duration::from_secs(60))
}

fn apply_revoke_backoff(
    guard: &mut TunnelInner,
    my_gen: u64,
    registered_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> Option<std::time::Duration> {
    if guard.generation != my_gen {
        return None;
    }
    if should_reset_revoke_counter(registered_at, now) {
        guard.revoke_restarts = 0;
    }
    if guard.revoke_restarts < 3 {
        let delay = std::time::Duration::from_secs(2u64 << guard.revoke_restarts);
        guard.revoke_restarts += 1;
        Some(delay)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::guard::enforce_host_allowed;
    use axum::http::{HeaderMap, StatusCode};
    use std::time::Duration;

    #[test]
    fn parse_trycloudflare_url_extracts_valid_quick_tunnel_origin() {
        let sample = "2026-11-25T10:00:00Z INF |  https://quiet-river-42.trycloudflare.com  |";
        let url = parse_trycloudflare_url(sample).expect("must extract url");
        assert_eq!(url, "https://quiet-river-42.trycloudflare.com");
        assert_eq!(
            extract_https_host(&url).as_deref(),
            Some("quiet-river-42.trycloudflare.com")
        );
        assert_eq!(parse_trycloudflare_url("http://evil.trycloudflare.com"), None);
        assert_eq!(parse_trycloudflare_url("https://evil.example.com"), None);
    }

    #[tokio::test]
    async fn bounded_line_reader_caps_unterminated_stream_and_parses_url_after_newline() {
        let mut payload = vec![b'A'; 40 * 1024];
        payload.push(b'\n');
        payload.extend_from_slice(b"INF https://bounded-stream-88.trycloudflare.com\r\n");

        let mut reader = BufReader::new(&payload[..]);
        let mut buf = Vec::with_capacity(256);

        let first = read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES)
            .await
            .unwrap()
            .expect("first line");
        assert_eq!(first.len(), MAX_LINE_BYTES, "oversized line must be capped at MAX_LINE_BYTES");
        assert!(
            buf.len() <= MAX_LINE_BYTES,
            "internal line buffer must never grow past MAX_LINE_BYTES"
        );
        assert_eq!(parse_trycloudflare_url(&first), None);

        let second = read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES)
            .await
            .unwrap()
            .expect("second line after newline");
        assert_eq!(
            parse_trycloudflare_url(&second).as_deref(),
            Some("https://bounded-stream-88.trycloudflare.com")
        );

        assert_eq!(
            read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES)
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn dedicated_tunnel_listener_enforces_pin_auth_from_127_0_0_1() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());
        let handle = start_tunnel_http_server(Arc::clone(&state), 0)
            .await
            .expect("tunnel listener must bind 127.0.0.1:0");

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        // 1. Unauthenticated GET /api/live from 127.0.0.1 over tunnel listener -> 401 Unauthorized
        let url_live = format!("http://{}/api/live", handle.addr);
        let resp = client.get(&url_live).send().await.unwrap();
        assert_eq!(
            resp.status().as_u16(),
            StatusCode::UNAUTHORIZED.as_u16(),
            "tunnel listener must reject unauthenticated 127.0.0.1 /api/live with 401"
        );

        // 2. Unauthenticated GET /phone over tunnel listener -> 303 redirect to /pin
        let url_phone = format!("http://{}/phone", handle.addr);
        let resp_phone = client.get(&url_phone).send().await.unwrap();
        assert_eq!(resp_phone.status().as_u16(), StatusCode::SEE_OTHER.as_u16());

        // 3. POST /event from 127.0.0.1 over tunnel listener -> 403 Forbidden (hooks never trust tunnel)
        let url_ev = format!("http://{}/event", handle.addr);
        let resp_ev = client
            .post(&url_ev)
            .json(&serde_json::json!({"session_id":"s1","hook_event_name":"SessionStart"}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp_ev.status().as_u16(), StatusCode::FORBIDDEN.as_u16());

        // 4. Token query ?k=<token> is also rejected on ViaTunnel(true) -> 401
        let url_tok = format!("http://{}/api/live?k={}", handle.addr, state.auth.token());
        let resp_tok = client.get(&url_tok).send().await.unwrap();
        assert_eq!(resp_tok.status().as_u16(), StatusCode::UNAUTHORIZED.as_u16());

        // 5. Valid PIN unlock sets Secure cookie and allows /api/live with that cookie
        let url_pin = format!("http://{}/pin", handle.addr);
        let pin_resp = client
            .post(&url_pin)
            .json(&serde_json::json!({"pin": state.auth.current_pin(), "keep": true}))
            .send()
            .await
            .unwrap();
        assert_eq!(pin_resp.status().as_u16(), StatusCode::OK.as_u16());
        let set_cookie = pin_resp
            .headers()
            .get("set-cookie")
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(set_cookie.contains("; Secure"));
        let cookie_pair = set_cookie.split(';').next().unwrap();

        let authed_resp = client
            .get(&url_live)
            .header("cookie", cookie_pair)
            .send()
            .await
            .unwrap();
        assert_eq!(authed_resp.status().as_u16(), StatusCode::OK.as_u16());

        let _ = handle.shutdown.send(true);
    }

    #[tokio::test]
    async fn tunnel_manager_parses_stderr_url_updates_allowed_host_and_stops_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());

        #[cfg(windows)]
        let cmd = (
            PathBuf::from("cmd.exe"),
            vec![
                "/C".to_owned(),
                "echo INF https://amber-comet-77.trycloudflare.com 1>&2 & ping -n 4 127.0.0.1 >nul"
                    .to_owned(),
            ],
        );
        #[cfg(not(windows))]
        let cmd = (
            PathBuf::from("sh"),
            vec![
                "-c".to_owned(),
                "echo 'INF https://amber-comet-77.trycloudflare.com' >&2; sleep 4".to_owned(),
            ],
        );

        let initial = state
            .tunnel
            .start_with_command(Arc::clone(&state), Some(cmd))
            .await;
        assert!(matches!(initial.state.as_str(), "starting" | "on"));
        let port = initial.port.expect("ephemeral listener port must be set");

        let mut ready = false;
        for _ in 0..40 {
            let snap = state.tunnel.snapshot();
            if snap.state == "on"
                && snap.url.as_deref() == Some("https://amber-comet-77.trycloudflare.com")
            {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(ready, "tunnel manager must parse trycloudflare URL from stderr");
        assert_eq!(
            state.allowed_tunnel_host().as_deref(),
            Some("amber-comet-77.trycloudflare.com")
        );

        let mut h = HeaderMap::new();
        h.insert("host", "amber-comet-77.trycloudflare.com".parse().unwrap());
        assert_eq!(
            enforce_host_allowed(&h, state.allowed_tunnel_host().as_deref()),
            Ok(())
        );

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let resp = client
            .get(format!("http://127.0.0.1:{port}/api/live"))
            .header("host", "amber-comet-77.trycloudflare.com")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), StatusCode::UNAUTHORIZED.as_u16());

        let stopped = state.tunnel.stop();
        assert_eq!(stopped.state, "off");
        assert_eq!(stopped.url, None);
        assert_eq!(stopped.port, None);
        assert_eq!(state.allowed_tunnel_host(), None);
    }

    #[tokio::test]
    async fn concurrent_start_and_interleaved_stop_never_spawns_duplicates_or_resurrects() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());

        let make_cmd = || {
            #[cfg(windows)]
            {
                (
                    PathBuf::from("cmd.exe"),
                    vec![
                        "/C".to_owned(),
                        "echo INF https://race-guard-11.trycloudflare.com 1>&2 & ping -n 3 127.0.0.1 >nul"
                            .to_owned(),
                    ],
                )
            }
            #[cfg(not(windows))]
            {
                (
                    PathBuf::from("sh"),
                    vec![
                        "-c".to_owned(),
                        "echo 'INF https://race-guard-11.trycloudflare.com' >&2; sleep 3".to_owned(),
                    ],
                )
            }
        };

        // 1. Two concurrent start() calls coalesce: only one reserves and binds a listener.
        let (a, b) = tokio::join!(
            state.tunnel.start_with_command(Arc::clone(&state), Some(make_cmd())),
            state.tunnel.start_with_command(Arc::clone(&state), Some(make_cmd())),
        );
        assert!(matches!(a.state.as_str(), "starting" | "on"));
        assert!(matches!(b.state.as_str(), "starting" | "on"));
        assert!(
            a.port.is_some() ^ b.port.is_some() || a.port == b.port,
            "concurrent start() must never create two distinct listeners: a={a:?}, b={b:?}"
        );
        let _ = state.tunnel.stop();

        // 2. Interleaved start() + immediate stop() must never resurrect a stopped tunnel
        //    or leak an ephemeral listener Arc<AppState>.
        for _ in 0..5 {
            let st_clone = Arc::clone(&state);
            let start_fut = tokio::spawn(async move {
                st_clone
                    .tunnel
                    .start_with_command(Arc::clone(&st_clone), Some(make_cmd()))
                    .await
            });
            tokio::task::yield_now().await;
            let _ = state.tunnel.stop();
            let _ = start_fut.await.unwrap();
            let _ = state.tunnel.stop();
        }

        let snap = state.tunnel.snapshot();
        assert_eq!(snap.state, "off");
        assert_eq!(snap.port, None);
        assert_eq!(snap.url, None);

        // Give the axum graceful-shutdown task a moment to drop its Arc<AppState>.
        for _ in 0..40 {
            if Arc::strong_count(&state) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(
            Arc::strong_count(&state),
            1,
            "stopped tunnel must release all listener Arc<AppState> clones"
        );
    }

    #[tokio::test]
    async fn child_exit_automatically_shuts_down_listener_and_drops_app_state_arc() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());

        #[cfg(windows)]
        let exit_cmd = (PathBuf::from("cmd.exe"), vec!["/C".to_owned(), "exit 1".to_owned()]);
        #[cfg(not(windows))]
        let exit_cmd = (PathBuf::from("sh"), vec!["-c".to_owned(), "exit 1".to_owned()]);

        let _ = state
            .tunnel
            .start_with_command(Arc::clone(&state), Some(exit_cmd))
            .await;

        let mut exited = false;
        for _ in 0..60 {
            if state.tunnel.snapshot().state == "error" && Arc::strong_count(&state) == 1 {
                exited = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(
            exited,
            "child exit must shut down ephemeral listener and drop Arc<AppState> (state={:?}, strong_count={})",
            state.tunnel.snapshot(),
            Arc::strong_count(&state)
        );
    }

    #[test]
    fn verify_sha256_validates_exact_hex_digest() {
        assert!(verify_sha256(
            b"hello",
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        ));
        assert!(!verify_sha256(
            b"hello",
            "0000000000000000000000000000000000000000000000000000000000000000"
        ));
    }

    #[tokio::test]
    async fn detects_tunnel_not_found_after_registered_connection() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());

        #[cfg(windows)]
        let cmd = (
            PathBuf::from("cmd.exe"),
            vec![
                "/C".to_owned(),
                "echo INF https://revoked-test-99.trycloudflare.com 1>&2 & echo INF Registered tunnel connection connIndex=0 1>&2 & echo ERR Tunnel not found 1>&2 & ping -n 6 127.0.0.1 >nul".to_owned(),
            ],
        );
        #[cfg(not(windows))]
        let cmd = (
            PathBuf::from("sh"),
            vec![
                "-c".to_owned(),
                "echo 'INF https://revoked-test-99.trycloudflare.com' >&2; echo 'INF Registered tunnel connection connIndex=0' >&2; echo 'ERR Tunnel not found' >&2; sleep 6".to_owned(),
            ],
        );

        let _ = state
            .tunnel
            .start_with_command(Arc::clone(&state), Some(cmd))
            .await;

        let mut revoked = false;
        for _ in 0..50 {
            let snap = state.tunnel.snapshot();
            if snap.error.as_deref().is_some_and(|e| e.to_ascii_lowercase().contains("revoked") || e.to_ascii_lowercase().contains("not found")) {
                revoked = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let _ = state.tunnel.stop();
        assert!(
            revoked,
            "TunnelManager must detect 'Tunnel not found' after 'Registered tunnel connection' even while child stays alive"
        );
    }

    #[tokio::test]
    async fn tunnel_revoked_does_not_restart_after_explicit_stop() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());

        #[cfg(windows)]
        let cmd = (
            PathBuf::from("cmd.exe"),
            vec![
                "/C".to_owned(),
                "echo INF https://revoked-test-100.trycloudflare.com 1>&2 & echo INF Registered tunnel connection connIndex=0 1>&2 & echo ERR Tunnel not found 1>&2 & ping -n 4 127.0.0.1 >nul".to_owned(),
            ],
        );
        #[cfg(not(windows))]
        let cmd = (
            PathBuf::from("sh"),
            vec![
                "-c".to_owned(),
                "echo 'INF https://revoked-test-100.trycloudflare.com' >&2; echo 'INF Registered tunnel connection connIndex=0' >&2; echo 'ERR Tunnel not found' >&2; sleep 4".to_owned(),
            ],
        );

        let _ = state
            .tunnel
            .start_inner(Arc::clone(&state), Some(cmd), true, false, None)
            .await;

        let mut saw_revoked = false;
        for _ in 0..60 {
            let snap = state.tunnel.snapshot();
            if snap.error.as_deref().is_some_and(|e| e.contains("revoked")) {
                saw_revoked = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(saw_revoked, "revoked state must trigger auto-restart timer");

        let stopped = state.tunnel.stop();
        assert_eq!(stopped.state, "off");

        // Wait past the 2s initial revoke backoff and ensure stop() cancelled the restart task.
        tokio::time::sleep(Duration::from_millis(2300)).await;
        let final_snap = state.tunnel.snapshot();
        assert_eq!(
            final_snap.state, "off",
            "explicit stop() during revoke backoff must prevent tunnel restart: {final_snap:?}"
        );
    }

    #[tokio::test]
    async fn restart_after_revoke_with_stale_generation_does_not_override_stop() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());
        let old_gen = {
            let guard = state.tunnel.inner.lock().unwrap();
            guard.generation
        };
        let stopped = state.tunnel.stop();
        assert_eq!(stopped.state, "off");

        let snap = state
            .tunnel
            .start_inner(Arc::clone(&state), None, true, true, Some(old_gen))
            .await;
        assert_eq!(
            snap.state, "off",
            "stale restart_after_revoke generation must not override stop()"
        );
    }

    #[test]
    fn revoke_counter_resets_after_healthy_uptime() {
        let now = std::time::Instant::now();
        let old = now - std::time::Duration::from_secs(65);
        assert!(should_reset_revoke_counter(Some(old), now));
        let fresh = now - std::time::Duration::from_secs(10);
        assert!(!should_reset_revoke_counter(Some(fresh), now));
        assert!(!should_reset_revoke_counter(None, now));
    }

    #[tokio::test]
    async fn cloudflared_not_found_returns_actionable_error() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());
        let missing = (
            dir.path().join("definitely-missing-cloudflared-bin"),
            Vec::new(),
        );
        let snap = state
            .tunnel
            .start_with_command(Arc::clone(&state), Some(missing))
            .await;
        assert_eq!(snap.state, "error");
        let err = snap.error.expect("must report error");
        assert!(
            err.contains("winget install Cloudflare.cloudflared") && err.contains("data/bin/"),
            "expected actionable install hint, got: {err}"
        );
    }

    #[test]
    fn stale_generation_does_not_reset_revoke_counter() {
        let mut guard = TunnelInner::new();
        guard.generation = 7;
        guard.revoke_restarts = 2;
        let now = std::time::Instant::now();
        let old_reg = now - std::time::Duration::from_secs(120);

        let delay = apply_revoke_backoff(&mut guard, 6, Some(old_reg), now);
        assert!(delay.is_none());
        assert_eq!(
            guard.revoke_restarts, 2,
            "stale generation must not reset active generation's revoke_restarts counter"
        );

        let active_delay = apply_revoke_backoff(&mut guard, 7, Some(old_reg), now);
        assert_eq!(active_delay, Some(Duration::from_secs(2)));
        assert_eq!(guard.revoke_restarts, 1);
    }
}
