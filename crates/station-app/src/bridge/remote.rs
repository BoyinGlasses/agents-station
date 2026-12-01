use super::*;

async fn post_remote_action(
    client: &reqwest::Client,
    base_url: &str,
    host_header: &str,
    cmd: &RemoteActionCmd,
    toast_tx: &mpsc::Sender<(String, String)>,
) -> bool {
    if cmd.path.is_empty() {
        return true;
    }
    let result = async {
        let response = client
            .post(format!("{base_url}{}", cmd.path))
            .header("host", host_header)
            .timeout(Duration::from_secs(3))
            .json(&cmd.body)
            .send().await.map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status().as_u16()));
        }
        response.json::<Value>().await.map_err(|e| e.to_string())
    }.await;
    let (ok, notice) = if let Some(label) = cmd.launch_toast_label.as_deref() {
        match result {
            Ok(value) => interpret_remote_launch_response(label, &value),
            Err(error) => (false, launch_error_toast(label, &error)),
        }
    } else {
        let error = match result {
            Ok(value) => {
                let error = value.get("error").filter(|v| !v.is_null());
                if value.get("ok").and_then(Value::as_bool) == Some(false) || error.is_some() {
                    Some(error.and_then(Value::as_str)
                        .or_else(|| value.get("code").and_then(Value::as_str))
                        .unwrap_or("request rejected").to_owned())
                } else {
                    None
                }
            }
            Err(error) => Some(error),
        };
        match error {
            Some(error) => (false, ("Agents Station".to_owned(), format!("Request failed: {error}"))),
            None => (true, ("Agents Station".to_owned(), "Done".to_owned())),
        }
    };
    if !ok || cmd.launch_toast_label.is_some() || matches!(cmd.path,
        "/api/perm" | "/api/denied" | "/api/loop" | "/api/ci" | "/api/undo"
        | "/api/tasks" | "/api/tasks/stop" | "/api/tasks/steer"
    ) {
        let _ = toast_tx.try_send(notice);
    }
    ok
}

#[cfg(test)]
mod action_tests {
    use super::*;

    #[tokio::test]
    async fn remote_action_toasts_follow_http_status_and_json_result() {
        for (path, status, body, expected_ok, expected_notice) in [
            ("/api/tasks/steer", "200 OK", r#"{"ok":true}"#, true, "Done"),
            ("/api/tasks/steer", "200 OK", r#"{"ok":false,"code":"notBusy"}"#, false, "notBusy"),
            ("/api/tasks/steer", "200 OK", r#"{"ok":true,"error":"refused"}"#, false, "refused"),
            ("/api/tasks/steer", "500 Internal Server Error", r#"{"ok":true}"#, false, "HTTP 500"),
            ("/api/tasks/steer", "200 OK", "invalid json", false, "Request failed"),
            ("/api/presence", "200 OK", r#"{"ok":true}"#, true, ""),
            ("/api/prefs", "200 OK", r#"{"ok":true}"#, true, ""),
            ("/api/presence", "500 Internal Server Error", "{}", false, "HTTP 500"),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut request = Vec::new();
                let mut byte = [0u8];
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let headers = String::from_utf8(request).unwrap();
                let length: usize = headers.lines().find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().unwrap())
                }).unwrap_or(0);
                stream.read_exact(&mut vec![0; length]).unwrap();
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            });
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            let (toast_tx, mut toast_rx) = mpsc::channel(2);
            let cmd = RemoteActionCmd {
                path, body: json!({"sid":"s", "text":"note"}),
                refresh: RefreshKind::Live, launch_toast_label: None,
            };
            assert_eq!(post_remote_action(&client, &format!("http://{addr}"), &addr.to_string(), &cmd, &toast_tx).await, expected_ok);
            if !expected_notice.is_empty() {
                let (_, notice) = toast_rx.try_recv().expect("server result must produce a toast");
                assert!(notice.contains(expected_notice), "{notice}");
            }
            assert!(toast_rx.try_recv().is_err());
            server.join().unwrap();
        }
    }

    #[tokio::test]
    async fn fetch_remote_telemetry_commits_sys_without_waiting_for_slow_vault() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for _ in 0..6 {
                let (mut stream, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut req = Vec::new();
                    let mut byte = [0u8; 1];
                    while !req.ends_with(b"\r\n\r\n") && req.len() < 8192 {
                        if stream.read_exact(&mut byte).await.is_err() {
                            return;
                        }
                        req.push(byte[0]);
                    }
                    let text = String::from_utf8_lossy(&req);
                    let path = text
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("");
                    let body = if path.starts_with("/api/sys") {
                        r#"{"mem":{"total":8589934592,"used":4294967296},"cpu":{"pct":12.0}}"#
                    } else if path.starts_with("/api/vault") {
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                        r#"{"ok":true,"items":[]}"#
                    } else if path.starts_with("/api/burn") {
                        r#"{"ok":true}"#
                    } else if path.starts_with("/api/chat") {
                        r#"{"ok":true,"msgs":[]}"#
                    } else {
                        r#"{"ok":true,"accounts":[]}"#
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let snap_lock = Arc::new(Mutex::new(RemoteSnapshot::default()));
        let base_url = format!("http://{addr}");
        let host_header = addr.to_string();
        let task = tokio::spawn({
            let client = client.clone();
            let snap_lock = Arc::clone(&snap_lock);
            async move {
                fetch_remote_telemetry(&client, &base_url, &host_header, &snap_lock).await;
            }
        });

        let deadline = tokio::time::Instant::now() + Duration::from_millis(600);
        let mut saw_sys_early = false;
        while tokio::time::Instant::now() < deadline {
            {
                let snap = snap_lock.lock().unwrap();
                if snap.sys.as_ref().is_some_and(|s| s.mem_total_gb > 0.0) {
                    assert!(
                        !snap.has_vault,
                        "sys must commit before slow /api/vault finishes"
                    );
                    saw_sys_early = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(saw_sys_early, "/api/sys must commit within 600ms despite 1500ms /api/vault");

        task.await.unwrap();
        assert!(snap_lock.lock().unwrap().has_vault);
        server.abort();
    }
}

pub(super) fn retain_visible_harnesses(items: &mut Vec<HarnessDockItem>) {
    items.retain(|h| {
        h.id != "zcode"
            || matches!(
                h.status,
                HarnessStatus::RunningHooked | HarnessStatus::InstalledHooked
            )
    });
}

pub(super) fn apply_remote_snapshot_to_ui(snap: &RemoteSnapshot, ui: &mut UiState) {
    if !snap.harnesses.is_empty() {
        let mut items = snap.harnesses.clone();
        retain_visible_harnesses(&mut items);
        ui.harnesses = items;
    }
    if snap.has_snapshot {
        ui.sessions = snap.sessions.clone();
        ui.session_todo_lists = snap.session_todo_lists.clone();
        let mut perms = snap.pending_perms.clone();
        for ci in &snap.ci_alerts {
            if !perms.iter().any(|p| p.id == ci.id) {
                perms.push(ci.clone());
            }
        }
        ui.pending_perms = perms;
        ui.feed = snap.feed.clone();
        ui.kpi_tasks = snap.kpi_tasks;
        ui.kpi_edits = snap.kpi_edits;
        ui.kpi_cmds = snap.kpi_cmds;
        ui.kpi_reads = snap.kpi_reads;
        if let Some(sel) = ui.selected_session.as_deref()
            && !ui.sessions.iter().any(|s| s.id == sel)
        {
            ui.selected_session = None;
        }
    }
    if snap.has_pins {
        ui.session_pins = snap.pins.clone();
    }
    for s in &mut ui.sessions {
        s.pinned = ui.session_pins.get(&s.id).is_some_and(|v| !v.is_empty());
    }
    if snap.has_todos {
        ui.session_todos = snap.todos.clone();
    }
    if !snap.accounts.is_empty() {
        ui.accounts = snap.accounts.clone();
    }
    if let Some(pin) = &snap.pairing_pin {
        ui.pairing_pin = pin.clone();
    }
    if let Some(sys) = &snap.sys {
        ui.sys = sys.clone();
    }
    if let Some(mac) = &snap.mac_drawer {
        merge_mac_drawer_telemetry(&mut ui.mac_drawer, mac.clone());
    }
    if !snap.mac_ram_history.is_empty() {
        ui.mac_ram_history = snap.mac_ram_history.clone();
    }
    if !snap.mac_swap_history.is_empty() {
        ui.mac_swap_history = snap.mac_swap_history.clone();
    }
    if let Some(burn) = &snap.burn {
        ui.burn = burn.clone();
    }
    if snap.has_chat {
        ui.chat = snap.chat.clone();
        ui.chat_pinned_id = snap.chat_pinned_id.clone();
        ui.chat_typing = snap.chat_typing.clone();
    }
    if snap.has_vault {
        ui.vault_results = snap.vault_results.clone();
    }
}

pub(super) async fn fetch_remote_live(
    client: &reqwest::Client,
    base_url: &str,
    host_header: &str,
    snap_lock: &Arc<Mutex<RemoteSnapshot>>,
) {
    if let Ok(resp) = client
        .get(format!("{base_url}/api/live"))
        .header("host", host_header)
        .timeout(Duration::from_secs(2))
        .send()
        .await
        && resp.status().is_success()
        && let Ok(val) = resp.json::<Value>().await
    {
        apply_snapshot_to_remote(snap_lock, &val);
    }
}

pub(super) async fn fetch_remote_harnesses(
    client: &reqwest::Client,
    base_url: &str,
    host_header: &str,
    snap_lock: &Arc<Mutex<RemoteSnapshot>>,
) {
    if let Ok(resp) = client
        .get(format!("{base_url}/api/harnesses"))
        .header("host", host_header)
        .timeout(Duration::from_secs(2))
        .send()
        .await
        && resp.status().is_success()
        && let Ok(val) = resp.json::<Value>().await
    {
        let harnesses = parse_harnesses_from_json(&val);
        let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
        snap.harnesses = harnesses;
    }
}

pub(super) async fn fetch_remote_chat(
    client: &reqwest::Client,
    base_url: &str,
    host_header: &str,
    snap_lock: &Arc<Mutex<RemoteSnapshot>>,
) {
    if let Ok(resp) = client
        .get(format!("{base_url}/api/chat"))
        .header("host", host_header)
        .timeout(Duration::from_secs(2))
        .send()
        .await
        && resp.status().is_success()
        && let Ok(val) = resp.json::<Value>().await
    {
        let (chat, pinned, typing) = parse_chat_from_json(&val);
        let ci_alerts = parse_ci_alerts_from_chat_json(&val);
        let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
        snap.chat = chat;
        snap.chat_pinned_id = pinned;
        snap.chat_typing = typing;
        snap.ci_alerts = ci_alerts;
        snap.has_chat = true;
    }
}

pub(super) async fn fetch_remote_telemetry(
    client: &reqwest::Client,
    base_url: &str,
    host_header: &str,
    snap_lock: &Arc<Mutex<RemoteSnapshot>>,
) {
    let get_json = |path: &str, timeout: Duration| {
        let url = format!("{base_url}{path}");
        async move {
            let resp = client
                .get(url)
                .header("host", host_header)
                .timeout(timeout)
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            resp.json::<Value>().await.ok()
        }
    };

    let sys_fut = async {
        if let Some(v) = get_json("/api/sys", Duration::from_secs(5)).await {
            let sys = parse_sys_from_json(&v);
            let mac_drawer = parse_mac_drawer_from_json(&v);
            let (ram_hist, swap_hist) = parse_mac_trend_from_json(&v);
            let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
            snap.sys = Some(sys);
            snap.mac_drawer = Some(mac_drawer);
            snap.mac_ram_history = ram_hist;
            snap.mac_swap_history = swap_hist;
        }
    };

    let burn_fut = async {
        let (burn_today, burn_30d) = tokio::join!(
            get_json("/api/burn?range=today", Duration::from_secs(3)),
            get_json("/api/burn?range=30d", Duration::from_secs(3)),
        );
        if let Some(today) = burn_today {
            let burn = parse_burn_from_json(&today, burn_30d.as_ref());
            let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
            snap.burn = Some(burn);
        }
    };

    let chat_fut = async {
        if let Some(v) = get_json("/api/chat", Duration::from_secs(2)).await {
            let (chat, pinned, typing) = parse_chat_from_json(&v);
            let ci_alerts = parse_ci_alerts_from_chat_json(&v);
            let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
            snap.chat = chat;
            snap.chat_pinned_id = pinned;
            snap.chat_typing = typing;
            snap.ci_alerts = ci_alerts;
            snap.has_chat = true;
        }
    };

    let vault_fut = async {
        if let Some(v) = get_json("/api/vault?limit=30", Duration::from_secs(5)).await {
            let items = parse_vault_from_json(&v);
            let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
            snap.vault_results = items;
            snap.has_vault = true;
        }
    };

    let accts_fut = async {
        if let Some(v) = get_json("/api/accounts", Duration::from_secs(2)).await {
            let accounts = parse_accounts_from_view(&v);
            let mut snap = snap_lock.lock().unwrap_or_else(|e| e.into_inner());
            snap.accounts = accounts;
        }
    };

    tokio::join!(sys_fut, burn_fut, chat_fut, vault_fut, accts_fut);
}

pub(super) fn spawn_attached_sse_client(
    base_url: String,
    host_header: String,
    snap_lock: Arc<Mutex<RemoteSnapshot>>,
    toast_tx: mpsc::Sender<(String, String)>,
    async_tx: mpsc::Sender<BridgeAsyncResult>,
) -> (
    mpsc::Sender<RemoteActionCmd>,
    mpsc::Sender<RemoteQueryCmd>,
    watch::Sender<bool>,
) {
    let (action_tx, mut action_rx) = mpsc::channel::<RemoteActionCmd>(REMOTE_ACTION_QUEUE_CAP);
    let (query_tx, mut query_rx) = mpsc::channel::<RemoteQueryCmd>(REMOTE_ACTION_QUEUE_CAP);
    let (tx, mut rx) = watch::channel(false);
    let _ = std::thread::Builder::new()
        .name("station-sse-client".to_owned())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(client) = reqwest::Client::builder().no_proxy().build() else {
                    return;
                };
                fetch_remote_harnesses(&client, &base_url, &host_header, &snap_lock).await;

                // Dedicated async query worker for /api/log, /api/undo, /api/prompt/rewrite, and Task 7 drawers.
                let client_q = client.clone();
                let base_q = base_url.clone();
                let host_q = host_header.clone();
                let async_q = async_tx.clone();
                let toast_q = toast_tx.clone();
                let snap_q = snap_lock.clone();
                let mut rx_q = rx.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            maybe_q = query_rx.recv() => {
                                let Some(q) = maybe_q else { break; };
                                match q {
                                    RemoteQueryCmd::FetchLog { session_id } => {
                                        let url = format!("{base_q}/api/log");
                                        let items = match client_q
                                            .get(url)
                                            .query(&[("id", session_id.as_str())])
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(3))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .map(|v| parse_log_items_from_json(&session_id, &v))
                                                .unwrap_or_default(),
                                            _ => Vec::new(),
                                        };
                                        let _ = async_q
                                            .try_send(BridgeAsyncResult::SessionLog { session_id, items });
                                    }
                                    RemoteQueryCmd::FetchUndo { session_id } => {
                                        let url = format!("{base_q}/api/undo");
                                        let view = match client_q
                                            .get(url)
                                            .query(&[("id", session_id.as_str())])
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(3))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .map(|v| parse_undo_view_from_json(&session_id, &v))
                                                .unwrap_or_else(|| SessionUndoView {
                                                    session_id: session_id.clone(),
                                                    loading: false,
                                                    ..Default::default()
                                                }),
                                            _ => SessionUndoView {
                                                session_id: session_id.clone(),
                                                loading: false,
                                                ..Default::default()
                                            },
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::SessionUndo(view));
                                    }
                                    RemoteQueryCmd::ApplyUndo { session_id, files } => {
                                        let url = format!("{base_q}/api/undo");
                                        let view = match client_q
                                            .post(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(6))
                                            .json(&json!({ "id": session_id, "files": files }))
                                            .send()
                                            .await
                                        {
                                            Ok(r) => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .map(|v| parse_undo_apply_from_json(&session_id, &v))
                                                .unwrap_or_else(|| SessionUndoView {
                                                    session_id: session_id.clone(),
                                                    loading: false,
                                                    error: Some("invalid undo response".to_owned()),
                                                    ..Default::default()
                                                }),
                                            Err(err) => SessionUndoView {
                                                session_id: session_id.clone(),
                                                loading: false,
                                                error: Some(err.to_string()),
                                                ..Default::default()
                                            },
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::SessionUndo(view));
                                    }
                                    RemoteQueryCmd::RewritePrompt { text, lang, target } => {
                                        let url = format!("{base_q}/api/prompt/rewrite");
                                        let res = match client_q
                                            .post(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(20))
                                            .json(&json!({ "text": text, "lang": lang }))
                                            .send()
                                            .await
                                        {
                                            Ok(r) => match r.json::<Value>().await {
                                                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                                                    Ok(v.get("text")
                                                        .and_then(Value::as_str)
                                                        .unwrap_or("")
                                                        .to_owned())
                                                }
                                                Ok(v) => Err(v
                                                    .get("message")
                                                    .or_else(|| v.get("code"))
                                                    .and_then(Value::as_str)
                                                    .unwrap_or("rewrite failed")
                                                    .to_owned()),
                                                Err(e) => Err(e.to_string()),
                                            },
                                            Err(e) => Err(e.to_string()),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::RewriteResult {
                                            target,
                                            res,
                                        });
                                    }
                                    RemoteQueryCmd::FetchWrapped => {
                                        let url = format!("{base_q}/api/wrapped");
                                        let res = match client_q
                                            .get(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(5))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .map(|v| parse_wrapped_from_json(&v))
                                                .map_err(|e| e.to_string()),
                                            Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
                                            Err(e) => Err(e.to_string()),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::WrappedSummary(res));
                                    }
                                    RemoteQueryCmd::FetchImage { id } => {
                                        let url = format!("{base_q}/api/image");
                                        let res = match client_q
                                            .get(url)
                                            .query(&[("id", id.as_str())])
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(4))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => {
                                                match read_response_bytes_bounded(r, MAX_CHAT_IMAGE_BYTES).await {
                                                    Ok(bytes) => {
                                                        tokio::task::spawn_blocking(move || {
                                                            decode_bounded_chat_preview(id, &bytes)
                                                        })
                                                        .await
                                                        .unwrap_or_else(|e| Err(e.to_string()))
                                                    }
                                                    Err(e) => Err(e),
                                                }
                                            }
                                            Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
                                            Err(e) => Err(e.to_string()),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::ChatImage(res));
                                    }
                                    RemoteQueryCmd::FetchBurn(range) => {
                                        let url = format!("{base_q}/api/burn");
                                        let res = match client_q
                                            .get(url)
                                            .query(&[("range", range.api_str())])
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(6))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .map(|v| parse_burn_drawer_from_json(range, &v))
                                                .map_err(|e| e.to_string()),
                                            Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
                                            Err(e) => Err(e.to_string()),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::BurnData(res));
                                    }
                                    RemoteQueryCmd::FetchTimeline(range) => {
                                        let url = format!("{base_q}/api/timeline");
                                        let (from, to) = timeline_range_bounds(range, now_ms());
                                        let res = match client_q
                                            .get(url)
                                            .query(&[
                                                ("from", from.to_string()),
                                                ("to", to.to_string()),
                                            ])
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(6))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<station_core::shared::timeline::TimelineResult>()
                                                .await
                                                .map(|t| timeline_result_to_drawer_state(range, &t))
                                                .map_err(|e| e.to_string()),
                                            Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
                                            Err(e) => Err(e.to_string()),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::TimelineData(res));
                                    }
                                    RemoteQueryCmd::FetchVaultList { query, fresh, seq } => {
                                        let url = format!("{base_q}/api/vault");
                                        let mut params: Vec<(&str, &str)> = vec![("limit", "60")];
                                        if !query.is_empty() {
                                            params.push(("q", query.as_str()));
                                        }
                                        if fresh {
                                            params.push(("fresh", "1"));
                                        }
                                        let (items, total_count, total_bytes) = match client_q
                                            .get(url)
                                            .query(&params)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(10))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .map(|v| parse_vault_list_from_json(&v))
                                                .unwrap_or_default(),
                                            _ => (Vec::new(), 0, 0),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::VaultList {
                                            seq,
                                            items,
                                            total_count,
                                            total_bytes,
                                        });
                                    }
                                    RemoteQueryCmd::FetchVaultTranscript { sid } => {
                                        let url = format!("{base_q}/api/vault/transcript");
                                        let rec = match client_q
                                            .get(url)
                                            .query(&[("sid", sid.as_str())])
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(8))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .and_then(|v| parse_vault_transcript_from_json(&v)),
                                            _ => None,
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::VaultTranscript(rec));
                                    }
                                    RemoteQueryCmd::FetchVaultReport => {
                                        let url = format!("{base_q}/api/vault/report");
                                        let res = match client_q
                                            .get(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(10))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .map(|v| parse_vault_report_from_json(&v))
                                                .map_err(|e| e.to_string()),
                                            Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
                                            Err(e) => Err(e.to_string()),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::VaultReport(res));
                                    }
                                    RemoteQueryCmd::FetchStranded { fresh } => {
                                        let url = format!("{base_q}/api/stranded");
                                        let req = if fresh {
                                            client_q.get(url).query(&[("fresh", "1")])
                                        } else {
                                            client_q.get(url)
                                        };
                                        let (items, repos) = match req
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(12))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .map(|v| parse_stranded_from_json(&v))
                                                .unwrap_or_default(),
                                            _ => (Vec::new(), 0),
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::StrandedData { items, repos });
                                    }
                                    RemoteQueryCmd::StrandedMutate {
                                        path,
                                        id,
                                        toast_title,
                                        toast_ok,
                                        toast_err,
                                    } => {
                                        let url = format!("{base_q}{path}");
                                        let ok = match client_q
                                            .post(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(12))
                                            .json(&json!({ "id": id }))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .and_then(|v| v.get("ok").and_then(Value::as_bool))
                                                .unwrap_or(false),
                                            _ => false,
                                        };
                                        let _ = toast_q.try_send((
                                            toast_title,
                                            if ok { toast_ok } else { toast_err },
                                        ));
                                        if ok && path.ends_with("/remove") {
                                            let scan_url = format!("{base_q}/api/stranded");
                                            if let Ok(r) = client_q
                                                .get(scan_url)
                                                .query(&[("fresh", "1")])
                                                .header("host", &host_q)
                                                .timeout(Duration::from_secs(12))
                                                .send()
                                                .await
                                                && r.status().is_success()
                                                && let Ok(v) = r.json::<Value>().await
                                            {
                                                let (items, repos) = parse_stranded_from_json(&v);
                                                let _ = async_q.try_send(BridgeAsyncResult::StrandedData { items, repos });
                                            }
                                        }
                                    }
                                    RemoteQueryCmd::SysMutate {
                                        path,
                                        body,
                                        toast_title,
                                        toast_ok,
                                        toast_err,
                                    } => {
                                        let url = format!("{base_q}{path}");
                                        let ok = match client_q
                                            .post(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(10))
                                            .json(&body)
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r
                                                .json::<Value>()
                                                .await
                                                .ok()
                                                .and_then(|v| v.get("ok").and_then(Value::as_bool))
                                                .unwrap_or(true),
                                            _ => false,
                                        };
                                        let _ = toast_q.try_send((
                                            toast_title,
                                            if ok { toast_ok } else { toast_err },
                                        ));
                                        fetch_remote_telemetry(&client_q, &base_q, &host_q, &snap_q).await;
                                    }
                                    RemoteQueryCmd::FetchAiAccounts => {
                                        let url = format!("{base_q}/api/accounts");
                                        if let Ok(r) = client_q
                                            .get(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(6))
                                            .send()
                                            .await
                                            && r.status().is_success()
                                            && let Ok(v) = r.json::<Value>().await
                                        {
                                            let _ = async_q.try_send(parse_ai_accounts_from_json(&v));
                                        }
                                    }
                                    RemoteQueryCmd::AiAccountMutate {
                                        provider,
                                        action,
                                        body,
                                        toast_title,
                                        toast_ok,
                                        toast_err,
                                    } => {
                                        let valid_action = !action.is_empty()
                                            && action
                                                .bytes()
                                                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                                        let url = if provider == AiProviderTab::Claude && action == "prepare" {
                                            format!("{base_q}/api/accounts")
                                        } else if valid_action {
                                            format!("{base_q}{}/{action}", provider.api_prefix())
                                        } else {
                                            String::new()
                                        };
                                        let (ok, code) = if url.is_empty() {
                                            (false, None)
                                        } else {
                                            match client_q
                                                .post(url)
                                                .header("host", &host_q)
                                                .timeout(Duration::from_secs(10))
                                                .json(&body)
                                                .send()
                                                .await
                                            {
                                                Ok(r) if r.status().is_success() => match r.json::<Value>().await {
                                                    Ok(v) => {
                                                        let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(true);
                                                        let code = v
                                                            .get("code")
                                                            .and_then(Value::as_str)
                                                            .map(str::to_owned);
                                                        (ok, code)
                                                    }
                                                    Err(_) => (true, None),
                                                },
                                                _ => (false, None),
                                            }
                                        };
                                        let _ = async_q.try_send(BridgeAsyncResult::AiAccountNotice {
                                            title: toast_title,
                                            ok,
                                            code,
                                            ok_msg: toast_ok,
                                            err_msg: toast_err,
                                        });
                                        if let Ok(r) = client_q
                                            .get(format!("{base_q}/api/accounts"))
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(6))
                                            .send()
                                            .await
                                            && r.status().is_success()
                                            && let Ok(v) = r.json::<Value>().await
                                        {
                                            let _ = async_q.try_send(parse_ai_accounts_from_json(&v));
                                        }
                                    }
                                    RemoteQueryCmd::FetchPhoneStatus => {
                                        let tun = match client_q
                                            .get(format!("{base_q}/api/tunnel"))
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(5))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r.json::<Value>().await.ok(),
                                            _ => None,
                                        };
                                        let push = match client_q
                                            .get(format!("{base_q}/api/push"))
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(4))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r.json::<Value>().await.ok(),
                                            _ => None,
                                        };
                                        if let Some(t) = tun {
                                            if let Some(pin) = t
                                                .get("pin")
                                                .and_then(Value::as_str)
                                                .filter(|s| !s.is_empty())
                                                && let Ok(mut snap) = snap_q.lock()
                                            {
                                                snap.pairing_pin = Some(pin.to_owned());
                                            }
                                            let _ = async_q.try_send(parse_phone_status_from_json(&t, push.as_ref()));
                                        }
                                    }
                                    RemoteQueryCmd::PhoneMutate {
                                        path,
                                        body,
                                        toast_title,
                                        toast_ok,
                                        toast_empty,
                                        toast_err,
                                    } => {
                                        let url = format!("{base_q}{path}");
                                        let resp_val = match client_q
                                            .post(url)
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(12))
                                            .json(&body)
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => {
                                                Some(r.json::<Value>().await.unwrap_or_else(|_| json!({ "ok": true })))
                                            }
                                            _ => None,
                                        };
                                        let ok = resp_val
                                            .as_ref()
                                            .and_then(|v| v.get("ok").and_then(Value::as_bool))
                                            .unwrap_or(resp_val.is_some());
                                        if let Some(pin) = resp_val
                                            .as_ref()
                                            .and_then(|v| v.get("pin"))
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            && let Ok(mut snap) = snap_q.lock()
                                        {
                                            snap.pairing_pin = Some(pin.to_owned());
                                        }
                                        let sent_zero = resp_val
                                            .as_ref()
                                            .and_then(|v| v.get("sent"))
                                            .and_then(Value::as_u64)
                                            == Some(0);
                                        let toast_body = if !ok {
                                            toast_err
                                        } else if sent_zero && let Some(empty_msg) = toast_empty {
                                            empty_msg
                                        } else {
                                            toast_ok
                                        };
                                        let _ = toast_q.try_send((toast_title, toast_body));
                                        let tun = match client_q
                                            .get(format!("{base_q}/api/tunnel"))
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(5))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r.json::<Value>().await.ok(),
                                            _ => None,
                                        };
                                        let push = match client_q
                                            .get(format!("{base_q}/api/push"))
                                            .header("host", &host_q)
                                            .timeout(Duration::from_secs(4))
                                            .send()
                                            .await
                                        {
                                            Ok(r) if r.status().is_success() => r.json::<Value>().await.ok(),
                                            _ => None,
                                        };
                                        if let Some(t) = tun {
                                            if let Some(pin) = t
                                                .get("pin")
                                                .and_then(Value::as_str)
                                                .filter(|s| !s.is_empty())
                                                && let Ok(mut snap) = snap_q.lock()
                                            {
                                                snap.pairing_pin = Some(pin.to_owned());
                                            }
                                            let _ = async_q.try_send(parse_phone_status_from_json(&t, push.as_ref()));
                                        }
                                    }
                                }
                            }
                            changed = rx_q.changed() => {
                                if changed.is_err() || *rx_q.borrow() {
                                    break;
                                }
                            }
                        }
                    }
                });

                // Single pooled outbound POST worker reusing the existing client & runtime.
                let client_a = client.clone();
                let base_a = base_url.clone();
                let host_a = host_header.clone();
                let snap_a = snap_lock.clone();
                let toast_a = toast_tx.clone();
                let mut rx_a = rx.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            maybe_cmd = action_rx.recv() => {
                                let Some(cmd) = maybe_cmd else {
                                    break;
                                };
                                let ok = post_remote_action(&client_a, &base_a, &host_a, &cmd, &toast_a).await;
                                if ok {
                                    match cmd.refresh {
                                        RefreshKind::Live => {
                                            fetch_remote_live(&client_a, &base_a, &host_a, &snap_a).await;
                                        }
                                        RefreshKind::Harnesses => {
                                            fetch_remote_harnesses(&client_a, &base_a, &host_a, &snap_a).await;
                                        }
                                        RefreshKind::Chat => {
                                            fetch_remote_chat(&client_a, &base_a, &host_a, &snap_a).await;
                                        }
                                        RefreshKind::All => {
                                            fetch_remote_live(&client_a, &base_a, &host_a, &snap_a).await;
                                            fetch_remote_telemetry(&client_a, &base_a, &host_a, &snap_a).await;
                                            fetch_remote_harnesses(&client_a, &base_a, &host_a, &snap_a).await;
                                        }
                                        RefreshKind::None => {}
                                    }
                                }
                            }
                            changed = rx_a.changed() => {
                                if changed.is_err() || *rx_a.borrow() {
                                    break;
                                }
                            }
                        }
                    }
                });

                // Periodic 1 Hz harness refresh + 3 Hz telemetry (sys/burn/chat/vault) alongside live SSE stream.
                let client_h = client.clone();
                let base_h = base_url.clone();
                let host_h = host_header.clone();
                let snap_h = snap_lock.clone();
                let mut rx_h = rx.clone();
                tokio::spawn(async move {
                    let mut tick = tokio::time::interval(HARNESS_POLL_INTERVAL);
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    let mut tele_tick = tokio::time::interval(TELEMETRY_POLL_INTERVAL);
                    tele_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        tokio::select! {
                            _ = tick.tick() => {
                                fetch_remote_harnesses(&client_h, &base_h, &host_h, &snap_h).await;
                            }
                            _ = tele_tick.tick() => {
                                fetch_remote_telemetry(&client_h, &base_h, &host_h, &snap_h).await;
                            }
                            changed = rx_h.changed() => {
                                if changed.is_err() || *rx_h.borrow() {
                                    break;
                                }
                            }
                        }
                    }
                });

                while !*rx.borrow() {
                    let stream_req = client
                        .get(format!("{base_url}/stream"))
                        .header("host", &host_header)
                        .header("accept", "text/event-stream")
                        .send();

                    let resp = tokio::select! {
                        r = stream_req => r,
                        changed = rx.changed() => {
                            if changed.is_err() || *rx.borrow() {
                                break;
                            }
                            continue;
                        }
                    };

                    if let Ok(mut resp) = resp
                        && resp.status().is_success()
                    {
                        let mut decoder = SseByteDecoder::new(MAX_SSE_LINE_BYTES);
                        loop {
                            let chunk = tokio::select! {
                                c = resp.chunk() => c,
                                changed = rx.changed() => {
                                    if changed.is_err() || *rx.borrow() {
                                        return;
                                    }
                                    continue;
                                }
                            };
                            match chunk {
                                Ok(Some(bytes)) => {
                                    let Ok(lines) = decoder.push_chunk(&bytes) else {
                                        // Line exceeded MAX_SSE_LINE_BYTES: drop and reconnect cleanly.
                                        break;
                                    };
                                    for line in lines {
                                        if let Some(data) = line.strip_prefix("data:") {
                                            let trimmed = data.trim();
                                            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                                                match val.get("k").and_then(Value::as_str) {
                                                    Some("snap") => {
                                                        apply_snapshot_to_remote(&snap_lock, &val);
                                                    }
                                                    Some("chat") => {
                                                        fetch_remote_chat(
                                                            &client,
                                                            &base_url,
                                                            &host_header,
                                                            &snap_lock,
                                                        )
                                                        .await;
                                                    }
                                                    _ => {
                                                        fetch_remote_live(
                                                            &client,
                                                            &base_url,
                                                            &host_header,
                                                            &snap_lock,
                                                        )
                                                        .await;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                Ok(None) | Err(_) => break,
                            }
                        }
                    }

                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(750)) => {}
                        changed = rx.changed() => {
                            if changed.is_err() || *rx.borrow() {
                                break;
                            }
                        }
                    }
                }
            });
        });
    (action_tx, query_tx, tx)
}
