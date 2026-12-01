use crate::fps::AdaptiveFpsState;
use crate::tray::{TrayState, notify_parent_hold_alert, notify_parent_in_tray};
use base64::Engine as _;
use bevy::app::AppExit;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::camera::{RenderTarget, Viewport};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::PrimaryWindow;
use bevy_egui::egui;
use chrono::{Datelike, Local, TimeZone, Timelike};
use serde_json::{Value, json};
use station_3d::{BackdropAssets, BackdropEntity, LayoutSpec, SfxKind, WorldEntity, WorldPalette};
use station_canvas2d::BrandRegistry;
use station_core::http::{AppState, HarnessApi, start_http_server};
use station_core::state::sessions::{PermDecision, now_ms};
use station_launcher::focus_launch::{Win32WindowLauncher, WindowLauncher};
use station_launcher::{HarnessService, HarnessStatus, LaunchOutcome};
use station_ui::icons::IconKind;
use station_ui::labels3d::{
    LabelPriority, ProjectedLabel, ProjectedLabelKind, accent_for_status, estimate_label_size,
    project_world_to_stage,
};
use station_ui::state::{
    AccountOption, AiAccountEntry, AiProviderTab, BilliardsHudState, BurnDayBucketUi, BurnDetailRow, BurnDrawerState,
    BurnProjectRowUi, BurnRange, BurnRoleRowUi, BurnSessionRowUi, BurnSnapshot, CacheWarmth,
    ChatImagePreview, ChatMessage, ChatPollOptUi, ChatPollUi, ChatRemindUi, ChatReplyRefUi,
    CleanupRowUi, ClipShape, DevServerUi, FeedEntry, HarnessDockItem, MacDrawerState,
    PendingPermCard, PhotoSize, PlaceCardAction, PlaceCardInfo, PlaceCardRow,
    PromptReportExampleUi, PromptReportUi, QuotaWindowUi, ReplayRange, SessionCard, SessionLogItem,
    SessionUndoView, StrandedItemUi, SysProcRow, SysSnapshot, TimelineDrawerState, TimelineRange,
    TimelineSpanRow, TodoItem, UiAction, UndoFileEntry, VaultListItem, VaultMsgUi,
    VaultTranscriptUi, WrappedSummaryUi, normalize_feed_kind, normalize_status,
};
use station_ui::theme::{ACCENT, AMBER, BLUE, GREEN, RED};
use station_ui::{ActiveDrawer, I18nStore, RewriteTarget, StageViewportRect, UiState, ViewMode};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};


mod actions_chat_tasks;
mod actions_office;
mod actions_sys_accounts;
mod capture_media;
mod labels;
mod parse;
mod remote;
mod sync;
#[cfg(test)]
mod tests_a;
#[cfg(test)]
mod tests_b;

pub use capture_media::export_headless_timelapse_mp4;
use capture_media::*;
pub use labels::{
    PlaceCardModel, build_place_card_model, compute_camera_viewport, project_stage_labels_to_ui,
    sync_camera_viewport_to_stage,
};
#[allow(unused_imports)]
pub(crate) use labels::{fp_prompt_to_label, fp_prop_i18n_key, is_night_for_hour};
use labels::*;
use parse::*;
use remote::*;
use sync::*;

const MAX_SSE_LINE_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHAT_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CHAT_DATA_URL_LEN: usize = 500_000;
const REMOTE_ACTION_QUEUE_CAP: usize = 64;
const TOAST_QUEUE_CAP: usize = 32;
const HARNESS_POLL_INTERVAL: Duration = Duration::from_secs(1);
const TELEMETRY_POLL_INTERVAL: Duration = Duration::from_secs(3);

/// Marks a Bevy GUI app running as the ephemeral `--gui-worker` child of `TrayDaemon`.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct GuiWorkerMode(pub bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMode {
    InProcess,
    AttachedHttp,
    BindError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefreshKind {
    None,
    Live,
    Harnesses,
    Chat,
    All,
}

struct RemoteActionCmd {
    path: &'static str,
    body: Value,
    refresh: RefreshKind,
    launch_toast_label: Option<String>,
}

enum RemoteQueryCmd {
    FetchLog { session_id: String },
    FetchUndo { session_id: String },
    ApplyUndo { session_id: String, files: Vec<String> },
    RewritePrompt {
        text: String,
        lang: String,
        target: RewriteTarget,
    },
    FetchWrapped,
    FetchImage { id: String },
    FetchBurn(BurnRange),
    FetchTimeline(TimelineRange),
    FetchVaultList { query: String, fresh: bool, seq: u64 },
    FetchVaultTranscript { sid: String },
    FetchVaultReport,
    FetchStranded { fresh: bool },
    StrandedMutate { path: &'static str, id: String, toast_title: String, toast_ok: String, toast_err: String },
    SysMutate { path: &'static str, body: Value, toast_title: String, toast_ok: String, toast_err: String },
    FetchAiAccounts,
    AiAccountMutate {
        provider: AiProviderTab,
        action: String,
        body: Value,
        toast_title: String,
        toast_ok: String,
        toast_err: String,
    },
    FetchPhoneStatus,
    PhoneMutate {
        path: &'static str,
        body: Value,
        toast_title: String,
        toast_ok: String,
        toast_empty: Option<String>,
        toast_err: String,
    },
}

enum BridgeAsyncResult {
    SessionLog {
        session_id: String,
        items: Vec<SessionLogItem>,
    },
    SessionUndo(SessionUndoView),
    RewriteResult {
        target: RewriteTarget,
        res: Result<String, String>,
    },
    WrappedSummary(Result<WrappedSummaryUi, String>),
    WrappedExported {
        rel_path: Option<String>,
        toast_title: String,
        toast_body: String,
    },
    ChatImage(Result<ChatImagePreview, String>),
    BurnData(Result<BurnDrawerState, String>),
    TimelineData(Result<TimelineDrawerState, String>),
    VaultList {
        seq: u64,
        items: Vec<VaultListItem>,
        total_count: usize,
        total_bytes: u64,
    },
    VaultTranscript(Option<VaultTranscriptUi>),
    VaultReport(Result<PromptReportUi, String>),
    StrandedData {
        items: Vec<StrandedItemUi>,
        repos: usize,
    },
    AiAccountsData {
        claude: Vec<AiAccountEntry>,
        claude_auto: bool,
        claude_move: bool,
        claude_resume: bool,
        codex: Vec<AiAccountEntry>,
        codex_auto: bool,
        codex_seat_note: String,
        ag: Vec<AiAccountEntry>,
        ag_auto: bool,
        ag_away: bool,
        ag_pending: Option<String>,
        ag_note: String,
    },
    AiAccountNotice {
        title: String,
        ok: bool,
        code: Option<String>,
        ok_msg: String,
        err_msg: String,
    },
    PhoneStatus {
        lan_on: bool,
        lan_ip: Option<String>,
        tunnel_on: bool,
        tunnel_state: String,
        tunnel_url: Option<String>,
        tunnel_domain: String,
        tunnel_error: Option<String>,
        phone_approve: bool,
        push_count: usize,
        pin: Option<String>,
    },
    WeatherFetched {
        code: u32,
        temp_c: f32,
    },
}

#[derive(Clone)]
struct PollerWakeup(Arc<Mutex<Option<std::sync::mpsc::Sender<()>>>>);

impl PollerWakeup {
    fn trigger(&self) {
        if let Ok(guard) = self.0.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(());
        }
    }
}

/// Runs `HarnessService::list()` on a dedicated 1 Hz background thread so Win32 process/window
/// enumeration never stalls the Bevy render thread. Drops cleanly by closing the wakeup channel.
struct HarnessPoller {
    latest_rx: watch::Receiver<Option<Vec<HarnessDockItem>>>,
    wakeup: PollerWakeup,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl HarnessPoller {
    fn spawn<L: WindowLauncher + 'static>(
        service: Arc<HarnessService<L>>,
        interval: Duration,
    ) -> Self {
        let (snap_tx, snap_rx) = watch::channel::<Option<Vec<HarnessDockItem>>>(None);
        let (wake_tx, wake_rx) = std::sync::mpsc::channel::<()>();
        let wakeup = PollerWakeup(Arc::new(Mutex::new(Some(wake_tx))));
        let join_handle = std::thread::Builder::new()
            .name("station-harness-scanner".to_owned())
            .spawn(move || {
                loop {
                    let items: Vec<HarnessDockItem> = service
                        .list()
                        .into_iter()
                        .map(|h| HarnessDockItem {
                            id: h.id,
                            label: h.label,
                            status: h.status,
                            custom: h.custom,
                            hook_agent: h.hook_agent,
                        })
                        .collect();
                    snap_tx.send_replace(Some(items));
                    match wake_rx.recv_timeout(interval) {
                        Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok();
        Self {
            latest_rx: snap_rx,
            wakeup,
            join_handle,
        }
    }

    fn take_latest(&mut self) -> Option<Vec<HarnessDockItem>> {
        if self.latest_rx.has_changed().unwrap_or(false) {
            self.latest_rx.borrow_and_update().clone()
        } else {
            None
        }
    }

    fn trigger_refresh(&self) {
        self.wakeup.trigger();
    }

    fn wakeup_handle(&self) -> PollerWakeup {
        self.wakeup.clone()
    }
}

impl Drop for HarnessPoller {
    fn drop(&mut self) {
        // Close the sole Sender so recv_timeout wakes immediately even if a launch thread holds PollerWakeup.
        if let Ok(mut guard) = self.wakeup.0.lock() {
            guard.take();
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

fn launch_outcome_toast(label: &str, outcome: &LaunchOutcome) -> (String, String) {
    match outcome {
        LaunchOutcome::FocusedExisting { pid } => (
            format!("Focused {label}"),
            format!("Switched to running {label} (PID {pid})"),
        ),
        LaunchOutcome::LaunchedNew => (
            format!("Launched {label}"),
            format!("Started {label} desktop app"),
        ),
        LaunchOutcome::NotInstalled => (
            format!("{label} not installed"),
            format!("Install {label} or add its .exe/.lnk via + Add"),
        ),
    }
}

fn launch_error_toast(label: &str, err: &str) -> (String, String) {
    (format!("Failed to open {label}"), err.to_owned())
}

fn parse_launch_outcome_from_json(val: &Value) -> Option<LaunchOutcome> {
    val.get("result")
        .and_then(|r| serde_json::from_value::<LaunchOutcome>(r.clone()).ok())
}

fn interpret_remote_launch_response(label: &str, val: &Value) -> (bool, (String, String)) {
    if val.get("ok").and_then(Value::as_bool) == Some(false) || val.get("error").is_some() {
        let err = val
            .get("error")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("launch failed");
        return (false, launch_error_toast(label, err));
    }
    match parse_launch_outcome_from_json(val) {
        Some(outcome) => (true, launch_outcome_toast(label, &outcome)),
        None => (false, launch_error_toast(label, "invalid launch response")),
    }
}

#[derive(Default, Clone)]
struct RemoteSnapshot {
    has_snapshot: bool,
    sessions: Vec<SessionCard>,
    pending_perms: Vec<PendingPermCard>,
    feed: Vec<FeedEntry>,
    kpi_tasks: u64,
    kpi_edits: u64,
    kpi_cmds: u64,
    kpi_reads: u64,
    harnesses: Vec<HarnessDockItem>,
    pairing_pin: Option<String>,
    sys: Option<SysSnapshot>,
    mac_drawer: Option<MacDrawerState>,
    mac_ram_history: Vec<f32>,
    mac_swap_history: Vec<f32>,
    burn: Option<BurnSnapshot>,
    has_chat: bool,
    chat: Vec<ChatMessage>,
    chat_pinned_id: Option<String>,
    chat_typing: Vec<String>,
    ci_alerts: Vec<PendingPermCard>,
    has_vault: bool,
    vault_results: Vec<(String, String)>,
    has_pins: bool,
    pins: HashMap<String, Vec<String>>,
    has_todos: bool,
    todos: Vec<TodoItem>,
    session_todo_lists: HashMap<String, Vec<TodoItem>>,
    accounts: Vec<AccountOption>,
}

/// Byte-buffered SSE line decoder that preserves multi-byte UTF-8 sequences split across
/// TCP chunks and bounds the maximum unterminated line length to prevent unbounded growth.
struct SseByteDecoder {
    buf: Vec<u8>,
    max_line_bytes: usize,
}

impl SseByteDecoder {
    fn new(max_line_bytes: usize) -> Self {
        Self {
            buf: Vec::new(),
            max_line_bytes,
        }
    }

    fn push_chunk(&mut self, chunk: &[u8]) -> Result<Vec<String>, ()> {
        let mut lines = Vec::new();
        let mut start = 0usize;

        while let Some(rel_nl) = chunk[start..].iter().position(|&b| b == b'\n') {
            let nl_idx = start + rel_nl;
            let seg = &chunk[start..nl_idx];
            if self.buf.len().saturating_add(seg.len()) > self.max_line_bytes {
                self.buf.clear();
                return Err(());
            }
            let line_bytes: &[u8] = if self.buf.is_empty() {
                seg
            } else {
                self.buf.extend_from_slice(seg);
                &self.buf
            };
            let trimmed = line_bytes.strip_suffix(b"\r").unwrap_or(line_bytes);
            lines.push(String::from_utf8_lossy(trimmed).into_owned());
            self.buf.clear();
            start = nl_idx + 1;
        }

        let tail = &chunk[start..];
        if !tail.is_empty() {
            if self.buf.len().saturating_add(tail.len()) > self.max_line_bytes {
                self.buf.clear();
                return Err(());
            }
            self.buf.extend_from_slice(tail);
        }

        Ok(lines)
    }
}

enum BridgeBackend {
    InProcess {
        app_state: Arc<AppState>,
        harnesses: Arc<HarnessService<Win32WindowLauncher>>,
        harness_poller: HarnessPoller,
        runtime_handle: Option<tokio::runtime::Handle>,
        _shutdown: Option<watch::Sender<bool>>,
    },
    AttachedHttp {
        snapshot: Arc<Mutex<RemoteSnapshot>>,
        action_tx: mpsc::Sender<RemoteActionCmd>,
        query_tx: mpsc::Sender<RemoteQueryCmd>,
        _shutdown: watch::Sender<bool>,
    },
    BindError {
        message: String,
        harnesses: Arc<HarnessService<Win32WindowLauncher>>,
        harness_poller: HarnessPoller,
    },
}

/// Fast synchronous loopback probe checking `GET /health` with explicit `Host: 127.0.0.1:{port}`
/// header and expecting HTTP `200` with body `"ok"`. Uses raw `TcpStream` so parent process
/// incurs zero TLS/reqwest overhead.
pub fn probe_local_health(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(350)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(350)));
    let req = format!(
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 1024];
    let mut total = 0usize;
    loop {
        match stream.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if total >= buf.len() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let Ok(resp) = std::str::from_utf8(&buf[..total]) else {
        return false;
    };
    let Some((head, body)) = resp.split_once("\r\n\r\n") else {
        return false;
    };
    let status_ok = head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200");
    status_ok && body.trim() == "ok"
}

/// Fast synchronous loopback `POST /api/presence { "focused": false }` used before exiting
/// `--gui-worker` so an attached HTTP daemon immediately releases focus without waiting for async queues.
pub fn post_presence_unfocused_sync(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(200)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let body = r#"{"focused":false}"#;
    let req = format!(
        "POST /api/presence HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    let Ok(n) = stream.read(&mut buf) else {
        return false;
    };
    let resp = std::str::from_utf8(&buf[..n]).unwrap_or("");
    resp.starts_with("HTTP/1.1 200") || resp.starts_with("HTTP/1.0 200")
}


#[derive(Resource)]
pub struct LiveServerBridge {
    backend: BridgeBackend,
    pub data_dir: PathBuf,
    pub assets_dir: PathBuf,
    port: u16,
    sync_timer: Timer,
    sys_sync_timer: Timer,
    sys_refresh_due: bool,
    banner_pushed: bool,
    seen_perm_ids: HashSet<String>,
    dismissed_ci_ids: HashSet<String>,
    last_window_focused: Option<bool>,
    feed_watermark_seeded: bool,
    last_seen_feed_id: u64,
    last_remote_feed_sig: Option<(String, String, String)>,
    last_session_statuses: HashMap<String, String>,
    weather_fetch_in_flight: Arc<std::sync::atomic::AtomicBool>,
    toast_tx: mpsc::Sender<(String, String)>,
    toast_rx: mpsc::Receiver<(String, String)>,
    async_tx: mpsc::Sender<BridgeAsyncResult>,
    async_rx: mpsc::Receiver<BridgeAsyncResult>,
}

impl LiveServerBridge {
    #[allow(clippy::too_many_arguments)]
    fn build_instance(
        backend: BridgeBackend,
        data_dir: PathBuf,
        assets_dir: PathBuf,
        port: u16,
        sync_interval_secs: f32,
        toast_tx: mpsc::Sender<(String, String)>,
        toast_rx: mpsc::Receiver<(String, String)>,
        async_tx: mpsc::Sender<BridgeAsyncResult>,
        async_rx: mpsc::Receiver<BridgeAsyncResult>,
    ) -> Self {
        let last_seen_feed_id = match &backend {
            BridgeBackend::InProcess { app_state, .. } => app_state
                .office
                .lock()
                .ok()
                .and_then(|o| o.feed.iter().map(|f| f.id).max())
                .unwrap_or(0),
            _ => 0,
        };
        Self {
            backend,
            data_dir,
            assets_dir,
            port,
            sync_timer: Timer::from_seconds(sync_interval_secs, TimerMode::Repeating),
            sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
            sys_refresh_due: true,
            banner_pushed: false,
            seen_perm_ids: HashSet::new(),
            dismissed_ci_ids: HashSet::new(),
            last_window_focused: None,
            feed_watermark_seeded: false,
            last_seen_feed_id,
            last_remote_feed_sig: None,
            last_session_statuses: HashMap::new(),
            weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            toast_tx,
            toast_rx,
            async_tx,
            async_rx,
        }
    }

    fn is_live_net(&self) -> bool {
        matches!(
            &self.backend,
            BridgeBackend::InProcess {
                runtime_handle: Some(_),
                ..
            } | BridgeBackend::AttachedHttp { .. }
        )
    }

    fn runtime_handle(&self) -> Option<tokio::runtime::Handle> {
        match &self.backend {
            BridgeBackend::InProcess { runtime_handle, .. } => runtime_handle.clone(),
            _ => None,
        }
    }

    pub fn connect_or_start(
        data_dir: PathBuf,
        assets_dir: PathBuf,
        host: String,
        port: u16,
        start_http: bool,
        prefer_attach: bool,
    ) -> Self {
        let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
        let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);

        if prefer_attach && probe_local_health(port) {
            let base_url = format!("http://127.0.0.1:{port}");
            let host_header = format!("127.0.0.1:{port}");
            let snapshot = Arc::new(Mutex::new(RemoteSnapshot::default()));
            let (action_tx, query_tx, shutdown) = spawn_attached_sse_client(
                base_url,
                host_header,
                snapshot.clone(),
                toast_tx.clone(),
                async_tx.clone(),
            );
            return Self::build_instance(
                BridgeBackend::AttachedHttp {
                    snapshot,
                    action_tx,
                    query_tx,
                    _shutdown: shutdown,
                },
                data_dir,
                assets_dir,
                port,
                0.5,
                toast_tx,
                toast_rx,
                async_tx,
                async_rx,
            );
        }

        let bin_path =
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agents-station.exe"));
        let harnesses = Arc::new(HarnessService::new_win32(
            data_dir.clone(),
            bin_path,
            port,
        ));
        let harness_api: Arc<dyn HarnessApi> = harnesses.clone();

        let app_state = match AppState::new(data_dir.clone(), Some(harness_api)) {
            Ok(st) => Arc::new(st),
            Err(err) => {
                let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
                return Self::build_instance(
                    BridgeBackend::BindError {
                        message: format!("Failed to initialize station store: {err}"),
                        harnesses,
                        harness_poller,
                    },
                    data_dir,
                    assets_dir,
                    port,
                    1.0,
                    toast_tx,
                    toast_rx,
                    async_tx,
                    async_rx,
                );
            }
        };

        if !start_http {
            let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
            return Self::build_instance(
                BridgeBackend::InProcess {
                    app_state,
                    harnesses,
                    harness_poller,
                    runtime_handle: None,
                    _shutdown: None,
                },
                data_dir,
                assets_dir,
                port,
                1.0,
                toast_tx,
                toast_rx,
                async_tx,
                async_rx,
            );
        }

        let state_bg = app_state.clone();
        let host_bg = host.clone();
        let (tx, rx) = watch::channel(false);
        let (bind_tx, bind_rx) =
            std::sync::mpsc::sync_channel::<Result<tokio::runtime::Handle, String>>(1);

        let spawned = std::thread::Builder::new()
            .name("station-http".to_owned())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = bind_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                let rt_handle = rt.handle().clone();
                rt.block_on(async move {
                    match start_http_server(state_bg.clone(), &host_bg, port).await {
                        Ok(handle) => {
                            let _ = bind_tx.send(Ok(rt_handle));
                            let mut rx = rx;
                            while !*rx.borrow() {
                                if rx.changed().await.is_err() {
                                    break;
                                }
                            }
                            let _ = handle.shutdown.send(true);
                            let _ = state_bg.flush_all();
                        }
                        Err(err) => {
                            let _ = bind_tx.send(Err(err.to_string()));
                        }
                    }
                });
            });

        let bind_res = match spawned {
            Ok(_) => bind_rx
                .recv_timeout(Duration::from_secs(3))
                .unwrap_or_else(|_| Err("Timed out waiting for HTTP server bind".to_owned())),
            Err(e) => Err(e.to_string()),
        };

        match bind_res {
            Ok(rt_handle) => {
                let harness_poller =
                    HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
                Self::build_instance(
                    BridgeBackend::InProcess {
                        app_state,
                        harnesses,
                        harness_poller,
                        runtime_handle: Some(rt_handle),
                        _shutdown: Some(tx),
                    },
                    data_dir,
                    assets_dir,
                    port,
                    1.0,
                    toast_tx,
                    toast_rx,
                    async_tx,
                    async_rx,
                )
            }
            Err(err) => {
                // Re-check once in case another Agents Station daemon just finished binding :4310.
                if prefer_attach && probe_local_health(port) {
                    let base_url = format!("http://127.0.0.1:{port}");
                    let host_header = format!("127.0.0.1:{port}");
                    let snapshot = Arc::new(Mutex::new(RemoteSnapshot::default()));
                    let (action_tx, query_tx, shutdown) = spawn_attached_sse_client(
                        base_url,
                        host_header,
                        snapshot.clone(),
                        toast_tx.clone(),
                        async_tx.clone(),
                    );
                    Self::build_instance(
                        BridgeBackend::AttachedHttp {
                            snapshot,
                            action_tx,
                            query_tx,
                            _shutdown: shutdown,
                        },
                        data_dir,
                        assets_dir,
                        port,
                        0.5,
                        toast_tx,
                        toast_rx,
                        async_tx,
                        async_rx,
                    )
                } else {
                    let harness_poller =
                        HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
                    Self::build_instance(
                        BridgeBackend::BindError {
                            message: format!(
                                "Cannot bind http://{host}:{port} ({err}). Stop the conflicting process or change --port."
                            ),
                            harnesses,
                            harness_poller,
                        },
                        data_dir,
                        assets_dir,
                        port,
                        1.0,
                        toast_tx,
                        toast_rx,
                        async_tx,
                        async_rx,
                    )
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn from_existing_state_for_tests(
        data_dir: PathBuf,
        assets_dir: PathBuf,
        app_state: Arc<AppState>,
    ) -> Self {
        let harnesses = Arc::new(HarnessService::new_win32(
            data_dir.clone(),
            PathBuf::from("agents-station.exe"),
            0,
        ));
        let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
        let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
        let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
        Self::build_instance(
            BridgeBackend::InProcess {
                app_state,
                harnesses,
                harness_poller,
                runtime_handle: None,
                _shutdown: None,
            },
            data_dir,
            assets_dir,
            0,
            1.0,
            toast_tx,
            toast_rx,
            async_tx,
            async_rx,
        )
    }

    pub fn mode(&self) -> BridgeMode {
        match &self.backend {
            BridgeBackend::InProcess { .. } => BridgeMode::InProcess,
            BridgeBackend::AttachedHttp { .. } => BridgeMode::AttachedHttp,
            BridgeBackend::BindError { .. } => BridgeMode::BindError,
        }
    }

    pub fn bind_error_message(&self) -> Option<&str> {
        match &self.backend {
            BridgeBackend::BindError { message, .. } => Some(message.as_str()),
            _ => None,
        }
    }

    /// Immediately clears `presence_focused = false` on the active daemon (in-process or attached HTTP)
    /// so closing or minimizing the GUI never leaves hooks holding for 45s.
    pub fn notify_presence_unfocused(&self) {
        match &self.backend {
            BridgeBackend::InProcess { app_state, .. } => {
                if let Ok(mut office) = app_state.office.lock() {
                    office.presence_focused = false;
                }
            }
            BridgeBackend::AttachedHttp { .. } => {
                let _ = post_presence_unfocused_sync(self.port);
            }
            BridgeBackend::BindError { .. } => {}
        }
    }

    #[cfg(test)]
    pub fn remote_sessions(&self) -> Vec<SessionCard> {
        match &self.backend {
            BridgeBackend::AttachedHttp { snapshot, .. } => snapshot
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .sessions
                .clone(),
            _ => Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn remote_perms(&self) -> Vec<PendingPermCard> {
        match &self.backend {
            BridgeBackend::AttachedHttp { snapshot, .. } => snapshot
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending_perms
                .clone(),
            _ => Vec::new(),
        }
    }

    #[cfg(test)]
    fn in_process_state(&self) -> Option<Arc<AppState>> {
        match &self.backend {
            BridgeBackend::InProcess { app_state, .. } => Some(app_state.clone()),
            _ => None,
        }
    }

    #[cfg(test)]
    fn enqueue_remote_action(&self, path: &'static str, body: Value, refresh: RefreshKind) -> bool {
        match &self.backend {
            BridgeBackend::AttachedHttp { action_tx, .. } => {
                action_tx
                    .try_send(RemoteActionCmd {
                        path,
                        body,
                        refresh,
                        launch_toast_label: None,
                    })
                    .is_ok()
            }
            _ => false,
        }
    }
}

pub struct LiveServerBridgePlugin {
    pub data_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub host: String,
    pub port: u16,
    pub start_http: bool,
}


impl Plugin for LiveServerBridgePlugin {
    fn build(&self, app: &mut App) {
        let bridge = LiveServerBridge::connect_or_start(
            self.data_dir.clone(),
            self.assets_dir.clone(),
            self.host.clone(),
            self.port,
            self.start_http,
            true,
        );
        app.insert_resource(bridge)
            .init_resource::<PendingPhotoCapture>()
            .init_resource::<PendingTimelapseCapture>()
            .add_systems(
                Update,
                (
                    sync_live_state_to_ui,
                    drive_pending_photo_capture,
                    drive_pending_timelapse_capture,
                    process_ui_actions,
                    handle_your_turn_shortcut_system,
                    step_demo_simulation_system,
                    step_replay_system,
                    sync_live_sessions_to_3d,
                    sync_portraits_to_ui_system,
                    sync_life_world_data_system,
                    sync_csgt_and_quality_to_ui_system,
                    handle_picking_events,
                )
                    .chain()
                    .before(station_3d::LightingSyncSet),
            );
    }
}


#[derive(SystemParam)]
struct WorldActionParams<'w, 's> {
    world_q: Query<'w, 's, Entity, With<WorldEntity>>,
    backdrop_q: Query<'w, 's, Entity, With<BackdropEntity>>,
    lite_cam_q: Query<'w, 's, Entity, With<station_3d::Lite2dCamera>>,
    pal: Option<ResMut<'w, WorldPalette>>,
    backdrop_assets: Option<ResMut<'w, BackdropAssets>>,
    ibl: Option<Res<'w, station_3d::OfficeIbl>>,
    chibi_meshes: Option<Res<'w, station_3d::ChibiMeshCache>>,
    portrait_studio: Option<ResMut<'w, station_3d::PortraitStudio>>,
    meshes: Option<ResMut<'w, Assets<Mesh>>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    images: Option<ResMut<'w, Assets<Image>>>,
    shared_fonts: Option<ResMut<'w, station_3d::SharedFontEngine>>,
    clear_color: ResMut<'w, ClearColor>,
    lighting: Option<ResMut<'w, station_3d::lights::LightingState>>,
    user_textures: Option<ResMut<'w, bevy_egui::EguiUserTextures>>,
}

#[derive(SystemParam)]
struct TrayActionParams<'w, 's> {
    worker_mode: Option<Res<'w, GuiWorkerMode>>,
    app_exit: EventWriter<'w, AppExit>,
    windows: Query<'w, 's, &'static mut Window>,
    fps: Option<ResMut<'w, AdaptiveFpsState>>,
    tray: Option<ResMut<'w, TrayState>>,
}


#[derive(SystemParam)]
struct AuxActionParams<'w, 's> {
    sfx: Option<ResMut<'w, station_3d::audio::SfxEngine>>,
    life: Option<ResMut<'w, station_3d::life::OfficeLifeState>>,
    camera_rig: Option<ResMut<'w, station_3d::camera::CameraRig>>,
    fp_ctrl: Option<ResMut<'w, station_3d::FirstPersonController>>,
    cam_q: Query<'w, 's, &'static mut Projection, With<station_3d::camera::MainOfficeCamera>>,
    demo: Option<ResMut<'w, station_3d::DemoSimState>>,
    replay: Option<ResMut<'w, station_3d::replay::ReplayState>>,
    postbox: Option<ResMut<'w, station_3d::PostboxState>>,
    incidents: Option<ResMut<'w, station_3d::IncidentState>>,
    tests_board: Option<ResMut<'w, station_3d::TestsBoardState>>,
    rocket_queue: Option<ResMut<'w, station_3d::RocketLaunchQueue>>,
    fire_drill: Option<ResMut<'w, station_3d::FireDrillState>>,
    pending_photo: Option<ResMut<'w, PendingPhotoCapture>>,
    pending_timelapse: Option<ResMut<'w, PendingTimelapseCapture>>,
    wb_q: Query<
        'w,
        's,
        &'static MeshMaterial3d<StandardMaterial>,
        With<station_3d::furniture::WhiteboardSurface>,
    >,
    primary_win_q: Query<'w, 's, Entity, With<PrimaryWindow>>,
}

fn persist_pref(bridge: &LiveServerBridge, key: &str, value: Value) {
    match &bridge.backend {
        BridgeBackend::InProcess { app_state, .. } => {
            if let Ok(mut prefs) = app_state.prefs.lock() {
                if key == "lang" {
                    if let Some(code) = value.as_str() {
                        let _ = prefs.set_lang(code);
                    }
                } else {
                    let _ = prefs.set(key, Some(value));
                }
            }
        }
        BridgeBackend::AttachedHttp { action_tx, .. } => {
            let mut map = serde_json::Map::new();
            map.insert(key.to_owned(), value);
            let _ = action_tx.try_send(RemoteActionCmd {
                path: "/api/prefs",
                body: Value::Object(map),
                refresh: RefreshKind::None,
                launch_toast_label: None,
            });
        }
        BridgeBackend::BindError { .. } => {
            let mut prefs = station_core::prefs::PrefsStore::load(&bridge.data_dir);
            if key == "lang" {
                if let Some(code) = value.as_str() {
                    let _ = prefs.set_lang(code);
                }
            } else {
                let _ = prefs.set(key, Some(value));
            }
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingWorldOp {
    None,
    UnloadToLite,
    UnloadForTray,
    EnsureMode3d,
    Rebuild3d,
    SwapBackdrop(station_3d::BackdropKind),
}

fn purge_portraits_and_textures(
    commands: &mut Commands,
    ps: Option<&mut station_3d::PortraitStudio>,
    imgs: &mut Assets<Image>,
    ut: Option<&mut bevy_egui::EguiUserTextures>,
    ui: &mut UiState,
) {
    if let Some(ps) = ps {
        let removed = ps.purge(commands, imgs);
        if let Some(ut) = ut {
            for h in &removed {
                ut.remove_image(h);
            }
        }
        ui.portraits.headshots.clear();
        ui.portraits.pixar_card = None;
        ui.portraits.toy_card = None;
    }
}

fn unload_world_if_possible(
    commands: &mut Commands,
    wp: &mut WorldActionParams<'_, '_>,
    ui: &mut UiState,
) {
    if let (Some(meshes), Some(mats), Some(imgs)) = (
        wp.meshes.as_deref_mut(),
        wp.materials.as_deref_mut(),
        wp.images.as_deref_mut(),
    ) {
        station_3d::unload_full_office_world(
            commands,
            wp.world_q.iter(),
            wp.pal.as_deref_mut(),
            wp.backdrop_assets.as_deref_mut(),
            wp.ibl.as_deref(),
            wp.chibi_meshes.as_deref(),
            meshes,
            mats,
            imgs,
        );
        purge_portraits_and_textures(
            commands,
            wp.portrait_studio.as_deref_mut(),
            imgs,
            wp.user_textures.as_deref_mut(),
            ui,
        );
    } else {
        for ent in &wp.world_q {
            commands.entity(ent).try_despawn();
        }
    }
}

fn rebuild_3d_office_world(
    commands: &mut Commands,
    wp: &mut WorldActionParams<'_, '_>,
    assets_dir: &std::path::Path,
    ui: &mut UiState,
    life: Option<&station_3d::life::OfficeLifeState>,
    eff_quality: station_3d::EffectiveQuality,
    has_world: bool,
) {
    if let (Some(meshes), Some(mats), Some(imgs), Some(shared_fonts)) = (
        wp.meshes.as_deref_mut(),
        wp.materials.as_deref_mut(),
        wp.images.as_deref_mut(),
        wp.shared_fonts.as_deref_mut(),
    ) {
        // Despawn Lite2dCamera only after confirming all resources exist so we never leave 0 cameras.
        for ent in &wp.lite_cam_q {
            commands.entity(ent).try_despawn();
        }
        if has_world {
            station_3d::unload_full_office_world(
                commands,
                wp.world_q.iter(),
                wp.pal.as_deref_mut(),
                wp.backdrop_assets.as_deref_mut(),
                wp.ibl.as_deref(),
                wp.chibi_meshes.as_deref(),
                meshes,
                mats,
                imgs,
            );
            purge_portraits_and_textures(
                commands,
                wp.portrait_studio.as_deref_mut(),
                imgs,
                wp.user_textures.as_deref_mut(),
                ui,
            );
        }
        let fonts = shared_fonts.get_or_init();
        let fallback_life = station_3d::life::OfficeLifeState::default();
        let active_life = life.unwrap_or(&fallback_life);
        station_3d::spawn_full_office_world_with_life_and_quality(
            commands,
            meshes,
            mats,
            imgs,
            fonts,
            assets_dir,
            ui.layout,
            ui.backdrop,
            ui.chibi_look,
            ui.night,
            active_life,
            eff_quality,
        );
    }
}

fn timeline_range_bounds(range: TimelineRange, now: u64) -> (u64, u64) {
    match range {
        TimelineRange::OneHour => (now.saturating_sub(3_600_000), now),
        TimelineRange::ThreeHours => (now.saturating_sub(10_800_000), now),
        TimelineRange::Today => (now.saturating_sub(86_400_000), now),
        TimelineRange::Yesterday => (
            now.saturating_sub(172_800_000),
            now.saturating_sub(86_400_000),
        ),
    }
}

fn timeline_result_to_drawer_state(
    range: TimelineRange,
    res: &station_core::shared::timeline::TimelineResult,
) -> TimelineDrawerState {
    let mut spans = Vec::new();
    for row in &res.rows {
        let is_sub = row.agent.is_some();
        let parent_session_id = if is_sub {
            Some(row.sess.clone())
        } else {
            None
        };
        let row_label = if row.name.is_empty() {
            row.sess.clone()
        } else {
            row.name.clone()
        };
        let row_agent = row.agent.clone().unwrap_or_else(|| "claude".to_owned());
        for (start, end, kind, label) in &row.spans {
            spans.push(TimelineSpanRow {
                session_id: row.key.clone(),
                parent_session_id: parent_session_id.clone(),
                project: row_label.clone(),
                agent: row_agent.clone(),
                tool: if label.is_empty() {
                    kind.clone()
                } else {
                    label.clone()
                },
                kind: kind.clone(),
                start_ms: *start as i64,
                end_ms: *end as i64,
            });
        }
    }
    TimelineDrawerState {
        range,
        loading: false,
        loaded_range: Some(range),
        window_start_ms: res.from as i64,
        window_end_ms: res.to as i64,
        work_ms: res.totals.work,
        wait_ms: res.totals.wait,
        turn_ms: res.totals.turn,
        prompts: res.totals.prompts,
        spans,
        error: None,
    }
}

fn sync_csgt_and_quality_to_ui_system(
    mut ui: ResMut<UiState>,
    quality: Option<Res<station_3d::OfficeQualityState>>,
    csgt: Option<Res<station_3d::street::scenes_b::CsgtCheckpointState>>,
) {
    if let Some(q) = quality.as_deref() {
        ui.quality_tier = q.tier;
        ui.effective_quality = q.effective;
    }
    if let Some(c) = csgt.as_deref() {
        ui.csgt_stop.step_index = c.stop_index as u8;
        ui.csgt_stop.offence_code = c.active_offence.code.to_owned();
        ui.csgt_stop.law_clause = c.active_offence.law_clause.to_owned();
        ui.csgt_stop.fine_min_k = c.active_offence.fine_min_k;
        ui.csgt_stop.fine_max_k = c.active_offence.fine_max_k;
        ui.csgt_stop.points_deducted = c.active_offence.points_deducted;
        ui.csgt_stop.alcohol_mg = c.active_offence.alcohol_mg;
        ui.csgt_stop.impound_days = c.active_offence.impound_days;
        ui.csgt_stop.plate = c.plate.clone();
        ui.csgt_stop.rider_name = c.rider_name.clone();
        ui.csgt_stop.officer_name = c.officer_name.clone();
        ui.csgt_stop.impounded_count = c.impounded_count;
    }
}


#[cfg(test)]
pub(crate) fn add_ui_action_system(app: &mut App) {
    app.add_systems(Update, process_ui_actions);
}

#[allow(clippy::too_many_arguments)]
fn process_ui_actions(
    mut commands: Commands,
    mut ui: ResMut<UiState>,
    mut i18n: ResMut<I18nStore>,
    mut bridge: ResMut<LiveServerBridge>,
    mut world_params: WorldActionParams,
    mut tray_params: TrayActionParams,
    mut aux: AuxActionParams,
    mut quality: Option<ResMut<station_3d::OfficeQualityState>>,
) {
    let has_world = !world_params.world_q.is_empty();
    let has_lite_cam = !world_params.lite_cam_q.is_empty();
    let mut pending_op = PendingWorldOp::None;

    let actions = ui.drain_actions();
    for action in actions {
        let action = match actions_office::try_handle(
            action,
            &mut commands,
            &mut ui,
            &mut i18n,
            &mut bridge,
            &mut world_params,
            &mut tray_params,
            &mut aux,
            &mut quality,
            has_world,
            &mut pending_op,
        ) {
            Ok(()) => continue,
            Err(a) => a,
        };
        let action = match actions_chat_tasks::try_handle(
            action,
            &mut commands,
            &mut ui,
            &mut i18n,
            &mut bridge,
            &mut world_params,
            &mut tray_params,
            &mut aux,
            &mut quality,
            has_world,
            &mut pending_op,
        ) {
            Ok(()) => continue,
            Err(a) => a,
        };
        let rem = actions_sys_accounts::try_handle(
            action,
            &mut commands,
            &mut ui,
            &mut i18n,
            &mut bridge,
            &mut world_params,
            &mut tray_params,
            &mut aux,
            &mut quality,
            has_world,
            &mut pending_op,
        );
        debug_assert!(rem.is_ok(), "unhandled UiAction variant: {:?}", rem);
    }

    // Execute at most ONE world transition per frame so deferred Commands never collide.
    match pending_op {
        PendingWorldOp::None => {}
        PendingWorldOp::UnloadForTray => {
            if has_world {
                unload_world_if_possible(&mut commands, &mut world_params, &mut ui);
            }
        }
        PendingWorldOp::UnloadToLite => {
            if has_world {
                unload_world_if_possible(&mut commands, &mut world_params, &mut ui);
            }
            if !has_lite_cam {
                station_3d::camera::spawn_lite_2d_camera(&mut commands);
            }
            world_params.clear_color.0 = Color::srgb(0.06, 0.075, 0.105);
        }
        PendingWorldOp::EnsureMode3d => {
            if !has_world {
                if world_params.materials.is_none() {
                    switch_lite_process_to_3d(bridge.port, &mut ui, &mut tray_params.app_exit);
                } else {
                    let eff_q = quality
                        .as_deref()
                        .map(|q| q.effective)
                        .unwrap_or(ui.effective_quality);
                    rebuild_3d_office_world(
                        &mut commands,
                        &mut world_params,
                        &bridge.assets_dir,
                        &mut ui,
                        aux.life.as_deref(),
                        eff_q,
                        false,
                    );
                }
            } else {
                for ent in &world_params.lite_cam_q {
                    commands.entity(ent).try_despawn();
                }
            }
        }
        PendingWorldOp::Rebuild3d => {
            if world_params.materials.is_none() {
                switch_lite_process_to_3d(bridge.port, &mut ui, &mut tray_params.app_exit);
            } else {
                let eff_q = quality
                    .as_deref()
                    .map(|q| q.effective)
                    .unwrap_or(ui.effective_quality);
                rebuild_3d_office_world(
                    &mut commands,
                    &mut world_params,
                    &bridge.assets_dir,
                    &mut ui,
                    aux.life.as_deref(),
                    eff_q,
                    has_world,
                );
            }
        }
        PendingWorldOp::SwapBackdrop(bk) => {
            if let (Some(p), Some(ba), Some(meshes), Some(mats), Some(imgs), Some(shared_fonts)) = (
                world_params.pal.as_deref_mut(),
                world_params.backdrop_assets.as_deref_mut(),
                world_params.meshes.as_deref_mut(),
                world_params.materials.as_deref_mut(),
                world_params.images.as_deref_mut(),
                world_params.shared_fonts.as_deref_mut(),
            ) {
                station_3d::backdrops::unload_backdrop(
                    &mut commands,
                    &world_params.backdrop_q,
                    ba,
                    meshes,
                    mats,
                    imgs,
                );
                let spec = station_3d::LayoutSpec::for_layout(ui.layout);
                let mut brands = BrandRegistry::new(bridge.assets_dir.clone());
                let fonts = shared_fonts.get_or_init();
                let active_night = world_params
                    .lighting
                    .as_deref()
                    .map(|l| l.is_night())
                    .unwrap_or(ui.night);
                let active_city = aux
                    .life
                    .as_deref()
                    .map(|l| l.weather_city.as_str())
                    .unwrap_or("");
                let active_temp = aux
                    .life
                    .as_deref()
                    .and_then(|l| l.temp_c)
                    .unwrap_or(31.0);
                let eff_q = quality
                    .as_deref()
                    .map(|q| q.effective)
                    .unwrap_or(ui.effective_quality);
                station_3d::backdrops::spawn_backdrop_with_quality_and_chibi(
                    &mut commands,
                    p,
                    meshes,
                    mats,
                    imgs,
                    ba,
                    &mut brands,
                    fonts,
                    &spec,
                    bk,
                    active_night,
                    active_city,
                    active_temp,
                    eff_q,
                    world_params.chibi_meshes.as_deref(),
                );
                brands.clear();
            }
        }
    }
}


/// Oracle `src/office/life/your-turn.js`: `KeyN` cycles to the next waiting or unseen-done session,
/// focuses the 3D camera onto its worker, selects the session card, and plays `SfxKind::Turn`.
#[allow(clippy::too_many_arguments)]
fn handle_your_turn_shortcut_system(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    input_cap: Option<Res<station_3d::UiInputCapture>>,
    fp_ctrl: Option<Res<station_3d::FirstPersonController>>,
    mut ui: ResMut<UiState>,
    mut your_turn: Option<ResMut<station_3d::YourTurnState>>,
    mut camera_rig: Option<ResMut<station_3d::camera::CameraRig>>,
    mut sfx: Option<ResMut<station_3d::audio::SfxEngine>>,
    q_workers: Query<(&station_3d::people::LiveSessionWorker, &Transform)>,
) {
    let Some(keys) = keys else {
        return;
    };
    if keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]) {
        return;
    }
    if input_cap.is_some_and(|c| c.wants_keyboard)
        || fp_ctrl.is_some_and(|f| f.active)
        || !keys.just_pressed(KeyCode::KeyN)
    {
        return;
    }

    let waiting_ids: Vec<&str> = ui
        .sessions
        .iter()
        .filter(|s| s.status == "wait")
        .map(|s| s.id.as_str())
        .collect();
    let Some(sid) = your_turn
        .as_deref_mut()
        .and_then(|yt| yt.next_needing_you(&waiting_ids))
    else {
        return;
    };

    ui.selected_session = Some(sid.clone());
    if let Some((_, tf)) = q_workers.iter().find(|(w, _)| w.session_id == sid)
        && let Some(rig) = camera_rig.as_deref_mut()
    {
        rig.state.goal_target = Some(Vec3::new(tf.translation.x, 0.9, tf.translation.z));
    }
    if let Some(sfx_eng) = sfx.as_deref_mut() {
        sfx_eng.play_sfx(SfxKind::Turn);
    }
}

fn switch_lite_process_to_3d_with<N, S>(
    port: u16,
    ui: &mut UiState,
    notify_parent: N,
    spawn_standalone: S,
) -> bool
where
    N: FnOnce() -> bool,
    S: FnOnce(u16) -> Result<(), String>,
{
    if notify_parent() {
        return true;
    }
    match spawn_standalone(port) {
        Ok(()) => true,
        Err(err) => {
            ui.view_mode = ViewMode::Lite2D;
            ui.push_toast("3D View", format!("Could not launch 3D window: {err}"));
            false
        }
    }
}

fn switch_lite_process_to_3d(
    port: u16,
    ui: &mut UiState,
    app_exit: &mut EventWriter<AppExit>,
) {
    let switched = switch_lite_process_to_3d_with(
        port,
        ui,
        crate::tray::request_parent_switch_3d,
        |p| {
            crate::tray::spawn_standalone_3d_app(p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    );
    if switched {
        app_exit.write(AppExit::Success);
    }
}

