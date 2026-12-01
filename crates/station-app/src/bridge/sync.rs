use super::*;

pub(super) fn parse_ui_perm_decision(decision: &str) -> Option<PermDecision> {
    match decision {
        "allow" | "approve" => Some(PermDecision::Allow),
        "always" => Some(PermDecision::Always),
        "deny" | "revise" => Some(PermDecision::Deny {
            reason: String::new(),
        }),
        "retry" => Some(PermDecision::Retry),
        "keep" => Some(PermDecision::Keep),
        _ => None,
    }
}

pub(super) fn summarize_structured_chat_card(
    kind: &str,
    work: Option<&serde_json::Value>,
    lp: Option<&serde_json::Value>,
    deny: Option<&serde_json::Value>,
    ci: Option<&serde_json::Value>,
) -> String {
    match kind {
        "work" => {
            let st = work
                .and_then(|v| v.get("state"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("work");
            let detail = work
                .and_then(|v| {
                    v.get("result")
                        .or_else(|| v.get("error"))
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                })
                .map(|s| s.trim().to_owned())
                .or_else(|| {
                    work.and_then(|v| v.get("steps"))
                        .and_then(serde_json::Value::as_array)
                        .and_then(|arr| arr.last())
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.trim().to_owned())
                });
            match detail {
                Some(d) => format!("[{st}] {d}"),
                None => format!("[{st}]"),
            }
        }
        "loop" => {
            let tool = lp
                .and_then(|v| v.get("tool"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("loop");
            let tries = lp
                .and_then(|v| v.get("tries").or_else(|| v.get("n")))
                .and_then(serde_json::Value::as_u64);
            let mins = lp
                .and_then(|v| v.get("mins").or_else(|| v.get("min")))
                .and_then(serde_json::Value::as_u64);
            match (tries, mins) {
                (Some(n), Some(m)) => format!("{tool} · {n}x / {m}m"),
                _ => tool.to_owned(),
            }
        }
        "deny" => {
            let tool = deny
                .and_then(|v| v.get("tool").or_else(|| v.get("toolType")))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("tool");
            let detail = deny
                .and_then(|v| v.get("detail").or_else(|| v.get("label")))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if detail.is_empty() {
                tool.to_owned()
            } else {
                format!("{tool}: {detail}")
            }
        }
        "ci" => {
            let wf = ci
                .and_then(|v| v.get("workflow").or_else(|| v.get("wf")))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("CI");
            let branch = ci
                .and_then(|v| v.get("branch"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let conc = ci
                .and_then(|v| v.get("conclusion"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("failure");
            if branch.is_empty() {
                format!("{wf}: {conc}")
            } else {
                format!("{wf} ({branch}): {conc}")
            }
        }
        _ => String::new(),
    }
}

pub(super) fn sync_office_chat_to_ui(office: &station_core::state::sessions::OfficeState, ui: &mut UiState) {
    ui.chat_pinned_id = office.chat.pinned.clone();
    ui.chat_typing = office.chat.typing.clone();
    ui.chat = office
        .chat
        .msgs
        .iter()
        .rev()
        .take(80)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|m| {
            !m.text.is_empty()
                || m.recalled
                || m.sticker.is_some()
                || m.photo.is_some()
                || m.poll.is_some()
                || m.remind.is_some()
                || matches!(m.kind.as_str(), "work" | "loop" | "deny" | "ci")
        })
        .map(|m| {
            let text = if m.text.is_empty()
                && matches!(m.kind.as_str(), "work" | "loop" | "deny" | "ci")
            {
                summarize_structured_chat_card(
                    &m.kind,
                    m.work.as_ref(),
                    m.r#loop.as_ref(),
                    m.deny.as_ref(),
                    m.ci.as_ref(),
                )
            } else {
                m.text.clone()
            };
            ChatMessage {
                id: m.id.clone(),
                from: m.from.clone().unwrap_or_else(|| "office".to_owned()),
                sender: m
                    .name
                    .clone()
                    .or_else(|| m.from.clone())
                    .unwrap_or_else(|| "Office".to_owned()),
                role: m.kind.clone(),
                text,
                ts: format_hhmm_ms(m.at),
                at_ms: m.at,
                tag: m.tag.clone(),
                recalled: m.recalled,
                sticker: m.sticker,
                photo: m.photo.clone(),
                reply: m.reply.as_ref().map(|r| ChatReplyRefUi {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    text: r.text.clone(),
                }),
                reacts: m.reacts.clone(),
                poll: m.poll.as_ref().map(|p| ChatPollUi {
                    q: p.q.clone(),
                    opts: p
                        .opts
                        .iter()
                        .map(|o| ChatPollOptUi {
                            t: o.t.clone(),
                            by: o.by.clone(),
                        })
                        .collect(),
                }),
                remind: m.remind.as_ref().map(|r| ChatRemindUi {
                    title: r.title.clone(),
                    at_ms: r.at,
                    repeat: r.repeat.clone(),
                    yes: r.yes.clone(),
                    no: r.no.clone(),
                    done: r.done,
                }),
            }
        })
        .collect();
}

pub(super) fn sync_office_core_to_ui(
    app_state: &AppState,
    dismissed_ci_ids: &HashSet<String>,
    ui: &mut UiState,
) {
    if let Ok(office) = app_state.office.lock() {
        let mut sessions: Vec<SessionCard> = office
            .sessions
            .values()
            .map(|s| {
                let tok = s.input_tokens.saturating_add(s.output_tokens);
                let ctx_pct = if s.ctx_max > 0 {
                    (s.ctx_tokens as f32 / s.ctx_max as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cache_warmth = match station_core::shared::cache_clock::cache_clock(
                    s.cache.as_ref(),
                    now_ms(),
                ) {
                    view if view.state == "warm" => {
                        CacheWarmth::Warm(((view.left as f64 / 60_000.0).round() as u32).max(1))
                    }
                    view if view.state == "cold" => CacheWarmth::Cold,
                    _ => CacheWarmth::Unknown,
                };
                let (git_branch, git_dirty) = match &s.git {
                    Some(g) => (
                        (!g.branch.is_empty()).then(|| g.branch.clone()),
                        g.dirty,
                    ),
                    None => (None, 0),
                };
                let mut activity_bars = [0.0_f32; 15];
                let now = now_ms();
                for f in &office.feed {
                    if f.sess == s.id {
                        let ago_bins = now.saturating_sub(f.ts) / 120_000;
                        if ago_bins < 15 {
                            activity_bars[14 - ago_bins as usize] += 1.0;
                        }
                    }
                }
                SessionCard {
                    id: s.id.clone(),
                    agent: s.agent.clone(),
                    project: s.name.clone(),
                    dir: s.cwd.clone(),
                    git_branch,
                    git_dirty,
                    cache_warmth,
                    todos_done: s.todos.iter().filter(|t| t.status == "done").count(),
                    todos_total: s.todos.len(),
                    status: normalize_status(&s.status).to_owned(),
                    model: s.model.clone().unwrap_or_else(|| "default".to_owned()),
                    last_prompt: s.last_prompt.clone().unwrap_or_default(),
                    last_reply: s.last_reply.clone().unwrap_or_default(),
                    tool: s.last.as_ref().map(|t| t.label.clone()),
                    tool_kind: s.last.as_ref().map(|t| t.kind.clone()),
                    desk: s.desk,
                    cost_usd: s.cost_usd,
                    tokens: if tok > 0 { tok } else { s.tool_calls * 420 },
                    ram_mb: None,
                    activity_bars,
                    whereabouts: None,
                    pinned: office.pins.contains_key(&s.id),
                    age_label: String::new(),
                    ctx_pct,
                    subagents: s
                        .subs
                        .iter()
                        .map(|sub| station_ui::state::SubagentItem {
                            id: sub.id.clone(),
                            label: sub.kind.clone(),
                            doing: if sub.desc.is_empty() {
                                sub.last.clone().unwrap_or_default()
                            } else {
                                sub.desc.clone()
                            },
                        })
                        .collect(),
                }
            })
            .collect();
        sessions.sort_by(|a, b| a.desk.cmp(&b.desk).then_with(|| a.id.cmp(&b.id)));
        ui.sessions = sessions;
        let mut session_todo_lists: HashMap<String, Vec<station_ui::state::TodoItem>> =
            HashMap::new();
        for s in office.sessions.values() {
            if s.todos.is_empty() {
                continue;
            }
            let list = s
                .todos
                .iter()
                .enumerate()
                .filter_map(|(idx, t)| {
                    let text = t.content.trim();
                    if text.is_empty() {
                        return None;
                    }
                    Some(station_ui::state::TodoItem {
                        id: format!("{}-todo-{idx}", s.id),
                        text: text.to_owned(),
                        done: matches!(t.status.as_str(), "done" | "completed"),
                        done_at: 0,
                    })
                })
                .collect::<Vec<_>>();
            if !list.is_empty() {
                session_todo_lists.insert(s.id.clone(), list);
            }
        }
        ui.session_todo_lists = session_todo_lists;
        if let Some(sel) = ui.selected_session.as_deref()
            && !ui.sessions.iter().any(|s| s.id == sel)
        {
            ui.selected_session = None;
        }

        let mut perms: Vec<PendingPermCard> = office
            .pending_perms
            .values()
            .map(|p| {
                let meta = if p.kind == "denied" {
                    office.chat.by_id(&p.id).and_then(|m| m.deny.as_ref()).map(|v| {
                        station_core::redact::redact_and_clip_json_value(
                            v,
                            station_core::redact::TOOL_INPUT_WIRE_MAX_STR_CHARS,
                        )
                    })
                } else {
                    None
                };
                PendingPermCard {
                    id: p.id.clone(),
                    session_id: p.sess.clone(),
                    agent: p.name.clone(),
                    tool: p.tool_type.clone(),
                    summary: p.detail.clone(),
                    kind: p.kind.clone(),
                    danger: p.danger.clone(),
                    tool_input: office.hold_tool_input(&p.id).map(|v| {
                        station_core::redact::redact_and_clip_json_value(
                            v,
                            station_core::redact::TOOL_INPUT_WIRE_MAX_STR_CHARS,
                        )
                    }),
                    meta,
                }
            })
            .collect();

        // Surface active stuck-loop alerts into `perm-stack`.
        for s in office.sessions.values() {
            if let Some(st) = office.loops.stuck_of(&s.id) {
                let stuck_id = format!("stuck:{}", s.id);
                if !perms.iter().any(|p| p.id == stuck_id) {
                    perms.push(PendingPermCard {
                        id: stuck_id,
                        session_id: s.id.clone(),
                        agent: s.name.clone(),
                        tool: "loop".to_owned(),
                        summary: st.label.clone().unwrap_or_default(),
                        kind: "stuck".to_owned(),
                        danger: None,
                        tool_input: None,
                        meta: Some(json!({
                            "stuck_kind": st.kind,
                            "stuck_n": st.n.unwrap_or(0),
                            "stuck_next": st.n.unwrap_or(0) + 1,
                            "stuck_mins": st.mins.unwrap_or(0),
                            "stuck_usd": st.usd,
                        })),
                    });
                }
            }
        }

        // Surface active red, unfixed CI failure alerts into `perm-stack`.
        for m in &office.chat.msgs {
            if m.kind == "ci"
                && !dismissed_ci_ids.contains(&m.id)
                && let Some(ci) = &m.ci
                && ci.get("state").and_then(Value::as_str) == Some("red")
                && ci.get("fix").and_then(Value::as_str).is_none()
                && !perms.iter().any(|p| p.id == m.id)
            {
                let wf = ci.get("wf").and_then(Value::as_str).unwrap_or("CI");
                let repo = ci.get("repo").and_then(Value::as_str).unwrap_or("");
                let branch = ci.get("branch").and_then(Value::as_str).unwrap_or("");
                let sess = ci
                    .get("sid")
                    .or_else(|| ci.get("sess"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                perms.push(PendingPermCard {
                    id: m.id.clone(),
                    session_id: sess.to_owned(),
                    agent: repo.to_owned(),
                    tool: wf.to_owned(),
                    summary: format!("{wf} · {repo} ({branch})"),
                    kind: "ci".to_owned(),
                    danger: None,
                    tool_input: None,
                    meta: Some(ci.clone()),
                });
            }
        }
        ui.pending_perms = perms;
        ui.session_pins = office.pins.clone();
        ui.session_todos = parse_todos_from_values(&office.todos);

        ui.feed = office
            .feed
            .iter()
            .rev()
            .take(30)
            .map(|f| FeedEntry {
                session_id: f.sess.clone(),
                ts_label: format_hhmm_ms(f.ts),
                agent: f.name.clone(),
                message: f.label.clone(),
                level: if f.kind == "error" || f.kind == "fail" {
                    "err".to_owned()
                } else if f.kind == "wait" {
                    "warn".to_owned()
                } else {
                    "info".to_owned()
                },
                kind: normalize_feed_kind(&f.kind).to_owned(),
                attention: matches!(f.kind.as_str(), "error" | "fail" | "wait"),
            })
            .collect();
        ui.kpi_tasks = office.sessions.values().map(|s| s.tool_calls).sum();
        ui.kpi_edits = office.sessions.values().map(|s| s.edits).sum();
        ui.kpi_cmds = office
            .feed
            .iter()
            .filter(|f| normalize_feed_kind(&f.kind) == "cmd")
            .count() as u64;
        ui.kpi_reads = office
            .feed
            .iter()
            .filter(|f| normalize_feed_kind(&f.kind) == "read")
            .count() as u64;

        sync_office_chat_to_ui(&office, ui);
    }
    if let Ok(accts) = app_state.claude_accounts.lock() {
        ui.accounts = parse_accounts_from_view(&accts.view());
    }
}

pub(super) fn sync_in_process_telemetry(
    app_state: &AppState,
    ui: &mut UiState,
    refresh_sys: bool,
    cast_events: Option<&mut station_3d::CastEvents>,
) {
    ui.pairing_pin = app_state.auth.current_pin();

    let now = now_ms();
    if let Ok(otel) = app_state.otel.lock() {
        let today = otel.burn_summary("today", now);
        let month = otel.burn_summary("30d", now);
        let per_model = today
            .by
            .get("model")
            .map(|rows| rows.iter().map(|r| (r.name.clone(), r.usd)).collect())
            .unwrap_or_default();
        ui.burn = BurnSnapshot {
            today_usd: today.total.row.usd,
            month_usd: month.total.row.usd,
            input_tokens: today.total.row.tok.input as u64,
            output_tokens: today.total.row.tok.out as u64,
            cache_read_tokens: today.total.row.tok.cache_read as u64,
            per_model,
        };
    }

    if let Ok(vault) = app_state.vault.lock() {
        ui.vault_results = vault
            .search(&ui.vault_query, 30)
            .into_iter()
            .map(|e| {
                let title = if e.title.is_empty() {
                    e.sid.clone()
                } else {
                    e.title.clone()
                };
                let body = if !e.first.is_empty() {
                    e.first.clone()
                } else {
                    e.cwd.clone()
                };
                (title, body)
            })
            .collect();
    }

    if refresh_sys {
        let snap = app_state.sys.snapshot();
        let gb = 1024.0 * 1024.0 * 1024.0;
        let disk_pct = if snap.disk.total > 0 {
            ((snap.disk.used as f64 / snap.disk.total as f64) * 100.0) as f32
        } else {
            0.0
        };
        let cpu_pct = snap
            .cpu
            .get("pct")
            .or_else(|| snap.cpu.get("used"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let mut ports = Vec::new();
        for srv in &snap.dev_servers {
            for &p in &srv.ports {
                ports.push((p, srv.label.clone()));
            }
        }
        let my_pid = std::process::id();
        let private_mb = app_state
            .sys
            .platform()
            .processes()
            .procs
            .get(&my_pid)
            .map(|p| (p.mem as f64 / (1024.0 * 1024.0)) as f32)
            .unwrap_or(ui.sys.private_mb);
        ui.sys = SysSnapshot {
            cpu_pct,
            mem_used_gb: (snap.mem.used as f64 / gb) as f32,
            mem_total_gb: (snap.mem.total as f64 / gb) as f32,
            disk_pct,
            ports,
            private_mb,
        };
        let auto_hours = app_state
            .prefs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auto_close();
        let mut sys_val = json!(snap);
        if let Some(obj) = sys_val.as_object_mut() {
            obj.insert("auto".to_owned(), json!({ "hours": auto_hours }));
        }
        merge_mac_drawer_telemetry(&mut ui.mac_drawer, parse_mac_drawer_from_json(&sys_val));
        let (ram_hist, swap_hist) = parse_mac_trend_from_json(&sys_val);
        if ram_hist.len() >= 2 {
            ui.mac_ram_history = ram_hist;
            ui.mac_swap_history = swap_hist;
        } else {
            let ram_r = if ui.sys.mem_total_gb > 0.0 {
                (ui.sys.mem_used_gb / ui.sys.mem_total_gb).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let swap_r = if ui.mac_drawer.swap_total_gb > 0.0 {
                (ui.mac_drawer.swap_used_gb / ui.mac_drawer.swap_total_gb).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.mac_ram_history = vec![ram_r, ram_r];
            ui.mac_swap_history = vec![swap_r, swap_r];
        }
        if let Some(ce) = cast_events {
            if !ui.demo_running {
                ce.battery_present = snap.battery.is_some();
                if let Some(b) = snap.battery {
                    ce.battery_pct = b.pct;
                    ce.battery_charging = b.charging;
                }
            } else {
                ce.battery_present = true;
            }
        }
    }
}

#[derive(SystemParam)]
pub(super) struct LiveLifeSyncParams<'w> {
    life: Option<ResMut<'w, station_3d::life::OfficeLifeState>>,
    postbox: Option<ResMut<'w, station_3d::PostboxState>>,
    incidents: Option<ResMut<'w, station_3d::IncidentState>>,
    tests_board: Option<ResMut<'w, station_3d::TestsBoardState>>,
    quota: Option<ResMut<'w, station_3d::QuotaBoardState>>,
    your_turn: Option<ResMut<'w, station_3d::YourTurnState>>,
    rocket_queue: Option<ResMut<'w, station_3d::RocketLaunchQueue>>,
    cast_events: Option<ResMut<'w, station_3d::CastEvents>>,
    sfx: Option<ResMut<'w, station_3d::audio::SfxEngine>>,
}

pub(super) fn forward_live_event_to_life(
    kind: &str,
    label: &str,
    desk: usize,
    lp: &mut LiveLifeSyncParams<'_>,
) {
    let k = kind.trim().to_ascii_lowercase();
    let l = label.trim().to_ascii_lowercase();
    match k.as_str() {
        "commit" => {
            if let Some(pb) = lp.postbox.as_deref_mut() {
                pb.on_commit();
            }
        }
        "push" => {
            if let Some(pb) = lp.postbox.as_deref_mut() {
                pb.on_push();
            }
            if let Some(rq) = lp.rocket_queue.as_deref_mut() {
                rq.pending = true;
            }
        }
        "deploy" => {
            if let Some(rq) = lp.rocket_queue.as_deref_mut() {
                rq.pending = true;
            }
        }
        "fail" | "error" => {
            if let Some(inc) = lp.incidents.as_deref_mut() {
                inc.record_failure();
            }
        }
        "test" => {
            if let Some(tb) = lp.tests_board.as_deref_mut() {
                tb.set_row(desk, station_3d::TestRunStatus::Running);
            }
        }
        "testok" | "test_pass" => {
            if let Some(tb) = lp.tests_board.as_deref_mut() {
                tb.set_row(desk, station_3d::TestRunStatus::Pass);
            }
        }
        "testfail" | "test_fail" => {
            if let Some(tb) = lp.tests_board.as_deref_mut() {
                tb.set_row(desk, station_3d::TestRunStatus::Fail);
            }
            if let Some(inc) = lp.incidents.as_deref_mut() {
                inc.record_failure();
            }
        }
        "quota" => {
            if let Some(q) = lp.quota.as_deref_mut() {
                q.set_exhausted(true, 1800.0);
            }
        }
        "cmd" | "bash" => {
            if l.contains("git commit") {
                if let Some(pb) = lp.postbox.as_deref_mut() {
                    pb.on_commit();
                }
            } else if l.contains("git push") {
                if let Some(pb) = lp.postbox.as_deref_mut() {
                    pb.on_push();
                }
                if let Some(rq) = lp.rocket_queue.as_deref_mut() {
                    rq.pending = true;
                }
            }
        }
        _ => {}
    }
}

pub(super) fn sync_live_quota_and_your_turn(
    ui: &UiState,
    bridge: &mut LiveServerBridge,
    unfocused_or_tray: bool,
    lp: &mut LiveLifeSyncParams<'_>,
) {
    // 1. QuotaBoardState from active AI accounts / quota windows
    if let Some(q) = lp.quota.as_deref_mut() {
        let now = now_ms();
        let mut saw_active_quota = false;
        let mut hit_limit_secs: Option<f32> = None;

        for acct in ui
            .ai_accounts
            .claude
            .iter()
            .chain(ui.ai_accounts.codex.iter())
            .chain(ui.ai_accounts.ag.iter())
        {
            if !acct.active {
                continue;
            }
            for w in &acct.windows {
                saw_active_quota = true;
                if w.pct >= 100.0 {
                    let rem = if w.resets_at_ms > now {
                        ((w.resets_at_ms - now) as f32 / 1000.0).max(60.0)
                    } else {
                        1800.0
                    };
                    hit_limit_secs = Some(hit_limit_secs.map_or(rem, |prev| prev.min(rem)));
                }
            }
        }
        if hit_limit_secs.is_none() {
            for a in &ui.accounts {
                if a.active
                    && let Some(pct) = a.pct
                {
                    saw_active_quota = true;
                    if pct >= 100 {
                        hit_limit_secs = Some(1800.0);
                        break;
                    }
                }
            }
        }
        if let Some(rem) = hit_limit_secs {
            q.set_exhausted(true, rem);
        } else if saw_active_quota && q.exhausted {
            q.set_exhausted(false, 0.0);
        }
    }

    // 2. YourTurnState: detect work -> rest (done) transitions while unfocused/in-tray
    let mut play_turn_sfx = false;
    if let Some(yt) = lp.your_turn.as_deref_mut() {
        if !unfocused_or_tray {
            yt.clear_all();
        } else {
            for s in &ui.sessions {
                if s.status == "rest"
                    && bridge
                        .last_session_statuses
                        .get(&s.id)
                        .is_some_and(|prev| prev == "work")
                {
                    let already_queued = yt.unseen_done.iter().any(|id| id == &s.id);
                    yt.mark_done(&s.id, false);
                    if !already_queued {
                        play_turn_sfx = true;
                    }
                }
            }
        }
    }
    if play_turn_sfx && let Some(sfx) = lp.sfx.as_deref_mut() {
        sfx.play_sfx(SfxKind::Turn);
    }
    bridge.last_session_statuses.clear();
    for s in &ui.sessions {
        bridge
            .last_session_statuses
            .insert(s.id.clone(), s.status.clone());
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sync_live_state_to_ui(
    time: Res<Time>,
    mut bridge: ResMut<LiveServerBridge>,
    mut ui: ResMut<UiState>,
    i18n: Option<Res<I18nStore>>,
    windows: Query<&Window>,
    mut tray: Option<ResMut<TrayState>>,
    mut life_params: LiveLifeSyncParams,
) {
    ui.clock_label = Local::now().format("%H:%M").to_string();

    if !bridge.banner_pushed {
        if let Some(err) = bridge.bind_error_message() {
            ui.server_banner = Some(err.to_owned());
        }
        bridge.banner_pushed = true;
    }

    while let Ok((title, body)) = bridge.toast_rx.try_recv() {
        ui.push_toast(title, body);
    }

    while let Ok(res) = bridge.async_rx.try_recv() {
        match res {
            BridgeAsyncResult::SessionLog { session_id, items } => {
                if ui.sessions.iter().any(|s| s.id == session_id) {
                    ui.session_logs.insert(session_id, items);
                }
            }
            BridgeAsyncResult::SessionUndo(view) => {
                ui.session_undo = Some(view);
            }
            BridgeAsyncResult::RewriteResult { target, res } => {
                if target == RewriteTarget::Compose {
                    ui.compose_rewriting = false;
                }
                let title = i18n
                    .as_deref()
                    .map(|t| t.tr("chat.coach.label"))
                    .unwrap_or_else(|| "chat.coach.label".to_owned());
                match res {
                    Ok(rewritten) if !rewritten.trim().is_empty() => {
                        match target {
                            RewriteTarget::Compose => ui.compose_draft = rewritten,
                            RewriteTarget::GroupChat => ui.chat_draft = rewritten,
                        }
                        let body = i18n
                            .as_deref()
                            .map(|t| t.tr("chat.coach.rewritten"))
                            .unwrap_or_else(|| "chat.coach.rewritten".to_owned());
                        ui.push_toast(title, body);
                    }
                    Ok(_) => {
                        let body = i18n
                            .as_deref()
                            .map(|t| t.tr("chat.coach.why.empty"))
                            .unwrap_or_else(|| "chat.coach.why.empty".to_owned());
                        ui.push_toast(title, body);
                    }
                    Err(err) => {
                        ui.push_toast(title, err);
                    }
                }
            }
            BridgeAsyncResult::WrappedSummary(res) => match res {
                Ok(mut summary) => {
                    summary.last_saved_path = ui.wrapped.last_saved_path.clone();
                    ui.wrapped = summary;
                }
                Err(err) => {
                    ui.wrapped.loading = false;
                    ui.wrapped.loaded = true;
                    ui.wrapped.error = Some(err);
                }
            },
            BridgeAsyncResult::WrappedExported {
                rel_path,
                toast_title,
                toast_body,
            } => {
                if let Some(path) = rel_path {
                    ui.wrapped.last_saved_path = Some(path);
                }
                ui.push_toast(toast_title, toast_body);
            }
            BridgeAsyncResult::ChatImage(res) => match res {
                Ok(preview) => {
                    ui.chat_preview_image = Some(preview);
                }
                Err(err) => {
                    let title = i18n
                        .as_deref()
                        .map(|t| t.tr("chat.photo"))
                        .unwrap_or_else(|| "chat.photo".to_owned());
                    ui.push_toast(title, err);
                }
            },
            BridgeAsyncResult::BurnData(res) => match res {
                Ok(data) => {
                    ui.burn_drawer = data;
                }
                Err(err) => {
                    ui.burn_drawer.loading = false;
                    ui.burn_drawer.loaded_range = Some(ui.burn_drawer.range);
                    ui.burn_drawer.error = Some(err);
                }
            },
            BridgeAsyncResult::TimelineData(res) => match res {
                Ok(data) => {
                    if data.range == TimelineRange::Today {
                        ui.waited_today_mins = (data.wait_ms / 60_000) as u32;
                    }
                    ui.timeline = data;
                }
                Err(err) => {
                    ui.timeline.loading = false;
                    ui.timeline.loaded_range = Some(ui.timeline.range);
                    ui.timeline.error = Some(err);
                }
            },
            BridgeAsyncResult::VaultList {
                seq,
                items,
                total_count,
                total_bytes,
            } => {
                if seq >= ui.vault_drawer.req_seq {
                    ui.vault_drawer.loading = false;
                    ui.vault_drawer.loaded = true;
                    ui.vault_drawer.items = items;
                    ui.vault_drawer.total_count = total_count;
                    ui.vault_drawer.total_bytes = total_bytes;
                }
            }
            BridgeAsyncResult::VaultTranscript(rec) => {
                ui.vault_drawer.transcript_loading = None;
                ui.vault_drawer.open_transcript = rec;
            }
            BridgeAsyncResult::VaultReport(res) => match res {
                Ok(report) => {
                    ui.vault_drawer.report = report;
                }
                Err(err) => {
                    ui.vault_drawer.report.loading = false;
                    ui.vault_drawer.report.loaded = true;
                    ui.vault_drawer.report.error = Some(err);
                }
            },
            BridgeAsyncResult::StrandedData { items, repos } => {
                ui.mac_drawer.stranded_loading = false;
                ui.mac_drawer.stranded_loaded = true;
                ui.mac_drawer.stranded = items;
                ui.mac_drawer.stranded_repos = repos;
            }
            BridgeAsyncResult::AiAccountsData {
                claude,
                claude_auto,
                claude_move,
                claude_resume,
                codex,
                codex_auto,
                codex_seat_note,
                ag,
                ag_auto,
                ag_away,
                ag_pending,
                ag_note,
            } => {
                ui.ai_accounts.loaded = true;
                ui.ai_accounts.claude_auto = claude_auto;
                ui.ai_accounts.claude_move = claude_move;
                ui.ai_accounts.claude_resume = claude_resume;
                ui.ai_accounts.codex = codex;
                ui.ai_accounts.codex_auto = codex_auto;
                ui.ai_accounts.codex_seat_note = codex_seat_note;
                ui.ai_accounts.ag = ag;
                ui.ai_accounts.ag_auto = ag_auto;
                ui.ai_accounts.ag_away = ag_away;
                ui.ai_accounts.ag_pending = ag_pending;
                ui.ai_accounts.ag_note = ag_note;
                ui.accounts = claude
                    .iter()
                    .map(|a| AccountOption {
                        slug: a.slug.clone(),
                        label: a.label.clone(),
                        active: a.active,
                        pct: a.windows.first().map(|w| w.pct.round().clamp(0.0, 100.0) as u32),
                    })
                    .collect();
                ui.ai_accounts.claude = claude;
            }
            BridgeAsyncResult::AiAccountNotice {
                title,
                ok,
                code,
                ok_msg,
                err_msg,
            } => {
                let body = if ok {
                    ok_msg
                } else {
                    code.as_deref()
                        .and_then(|c| i18n.as_deref().and_then(|tr| resolve_ai_error_code(tr, c)))
                        .unwrap_or(err_msg)
                };
                ui.push_toast(title, body);
            }
            BridgeAsyncResult::PhoneStatus {
                lan_on,
                lan_ip,
                tunnel_on,
                tunnel_state,
                tunnel_url,
                tunnel_domain,
                tunnel_error,
                phone_approve,
                push_count,
                pin,
            } => {
                ui.phone_modal.loaded = true;
                ui.phone_modal.lan_on = lan_on;
                ui.phone_modal.lan_ip = lan_ip;
                ui.phone_modal.tunnel_on = tunnel_on;
                ui.phone_modal.tunnel_state = tunnel_state;
                ui.phone_modal.tunnel_url = tunnel_url;
                ui.phone_modal.tunnel_domain = tunnel_domain.clone();
                if ui.phone_modal.tunnel_domain_draft.is_empty() && !tunnel_domain.is_empty() {
                    ui.phone_modal.tunnel_domain_draft = tunnel_domain;
                }
                ui.phone_modal.tunnel_error = tunnel_error;
                ui.phone_modal.phone_approve = phone_approve;
                ui.phone_modal.push_count = push_count;
                if let Some(p) = pin {
                    ui.pairing_pin = p;
                }
            }
            BridgeAsyncResult::WeatherFetched { code, temp_c } => {
                if let Some(l) = life_params.life.as_deref_mut() {
                    apply_weather_to_state(code, temp_c, l, &mut ui);
                } else {
                    let mut tmp = station_3d::life::OfficeLifeState::default();
                    apply_weather_to_state(code, temp_c, &mut tmp, &mut ui);
                }
            }
        }
    }

    match &mut bridge.backend {
        BridgeBackend::InProcess { harness_poller, .. }
        | BridgeBackend::BindError { harness_poller, .. } => {
            if let Some(mut items) = harness_poller.take_latest() {
                remote::retain_visible_harnesses(&mut items);
                if !items.is_empty() {
                    ui.harnesses = items;
                }
            }
        }
        BridgeBackend::AttachedHttp { snapshot, .. } => {
            if let Ok(snap) = snapshot.try_lock()
                && !snap.harnesses.is_empty()
                && ui.harnesses.is_empty()
            {
                let mut items = snap.harnesses.clone();
                remote::retain_visible_harnesses(&mut items);
                ui.harnesses = items;
            }
        }
    }

    let has_window = windows.iter().next().is_some();
    let window_focused = windows.iter().any(|w| w.visible && w.focused);
    let in_tray = tray.as_deref().is_some_and(|t| t.in_tray);
    let unfocused_or_tray = in_tray || !window_focused;

    if has_window && bridge.last_window_focused != Some(window_focused) {
        let sent = match &bridge.backend {
            BridgeBackend::InProcess { app_state, .. } => {
                if let Ok(mut office) = app_state.office.lock() {
                    office.presence_focused = window_focused;
                    true
                } else {
                    false
                }
            }
            BridgeBackend::AttachedHttp { action_tx, .. } => action_tx
                .try_send(RemoteActionCmd {
                    path: "/api/presence",
                    body: json!({ "focused": window_focused }),
                    refresh: RefreshKind::None,
                    launch_toast_label: None,
                })
                .is_ok(),
            BridgeBackend::BindError { .. } => true,
        };
        if sent {
            bridge.last_window_focused = Some(window_focused);
        }
    }

    bridge.sys_sync_timer.tick(time.delta());
    if bridge.sys_sync_timer.just_finished() {
        bridge.sys_refresh_due = true;
    }
    bridge.sync_timer.tick(time.delta());
    if !bridge.sync_timer.just_finished() {
        return;
    }

    let refresh_sys = bridge.sys_refresh_due;
    let mut synced_live_perms = false;
    let mut new_live_events: Vec<(String, String, usize)> = Vec::new();
    let bridge_ref = &mut *bridge;
    match &bridge_ref.backend {
        BridgeBackend::AttachedHttp { snapshot, .. } => {
            let snap = snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !ui.demo_running && !ui.replay_active {
                synced_live_perms = snap.has_snapshot;
                apply_remote_snapshot_to_ui(&snap, &mut ui);
                ui.pending_perms
                    .retain(|p| !(p.kind == "ci" && bridge_ref.dismissed_ci_ids.contains(&p.id)));
                if snap.has_snapshot {
                    let sig_of = |f: &FeedEntry| {
                        (f.ts_label.clone(), f.kind.clone(), f.message.clone())
                    };
                    if !bridge_ref.feed_watermark_seeded {
                        bridge_ref.feed_watermark_seeded = true;
                        bridge_ref.last_remote_feed_sig = snap.feed.first().map(sig_of);
                    } else if !snap.feed.is_empty() {
                        let mut fresh = Vec::new();
                        for f in &snap.feed {
                            if bridge_ref.last_remote_feed_sig.as_ref() == Some(&sig_of(f)) {
                                break;
                            }
                            let desk = ui
                                .sessions
                                .iter()
                                .find(|s| s.project == f.agent)
                                .map(|s| s.desk)
                                .unwrap_or(0);
                            fresh.push((f.kind.clone(), f.message.clone(), desk));
                        }
                        fresh.reverse();
                        new_live_events.extend(fresh);
                        bridge_ref.last_remote_feed_sig = Some(sig_of(&snap.feed[0]));
                    }
                }
            } else if let Some(pin) = &snap.pairing_pin {
                ui.pairing_pin = pin.clone();
            }
        }
        BridgeBackend::InProcess { app_state, .. } => {
            if !ui.demo_running && !ui.replay_active {
                synced_live_perms = true;
                sync_office_core_to_ui(app_state, &bridge_ref.dismissed_ci_ids, &mut ui);
                if let Ok(office) = app_state.office.lock() {
                    let mut max_id = bridge_ref.last_seen_feed_id;
                    for f in &office.feed {
                        if f.id > bridge_ref.last_seen_feed_id {
                            max_id = max_id.max(f.id);
                            let desk = office
                                .sessions
                                .get(&f.sess)
                                .map(|s| s.desk)
                                .unwrap_or(0);
                            new_live_events.push((f.kind.clone(), f.label.clone(), desk));
                        }
                    }
                    bridge_ref.last_seen_feed_id = max_id;
                }
            }
            sync_in_process_telemetry(
                app_state,
                &mut ui,
                refresh_sys,
                life_params.cast_events.as_deref_mut(),
            );
            if refresh_sys {
                bridge_ref.sys_refresh_due = false;
            }
        }
        BridgeBackend::BindError { .. } => {}
    }

    if !ui.demo_running && !ui.replay_active {
        for (kind, label, desk) in &new_live_events {
            forward_live_event_to_life(kind, label, *desk, &mut life_params);
            if ui.show_tool_toasts
                && matches!(kind.as_str(), "fail" | "stop" | "wait" | "ask" | "bash" | "edit")
                && !label.trim().is_empty()
            {
                ui.push_toast(kind.to_ascii_uppercase(), label.clone());
            }
        }
        sync_live_quota_and_your_turn(&ui, &mut bridge, unfocused_or_tray, &mut life_params);
    }

    if synced_live_perms {
        let mut current_ids = HashSet::with_capacity(ui.pending_perms.len());
        for perm in &ui.pending_perms {
            current_ids.insert(perm.id.clone());
            if bridge.seen_perm_ids.insert(perm.id.clone()) && unfocused_or_tray && ui.notify_perm {
                let _ = notify_parent_hold_alert(&perm.kind);
                if let Some(t) = tray.as_deref_mut() {
                    t.notifications_sent = t.notifications_sent.saturating_add(1);
                }
            }
        }
        bridge.seen_perm_ids.retain(|id| current_ids.contains(id));
    }
}

#[derive(SystemParam)]
#[allow(clippy::type_complexity)]
pub(super) struct LiveSync3dParams<'w, 's> {
    chibi_cache: Option<Res<'w, station_3d::ChibiMeshCache>>,
    pal: Option<ResMut<'w, WorldPalette>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    screen_mats: Option<Res<'w, station_3d::desks::ScreenMaterials>>,
    nav: Option<Res<'w, station_3d::NavGraph>>,
    layout: Option<Res<'w, station_3d::OfficeLayout>>,
    scratch: bevy::prelude::Local<'s, station_3d::LiveSyncScratch>,
    specs_buf: bevy::prelude::Local<'s, Vec<station_3d::LiveWorkerSpec>>,
    last_sync_sig: bevy::prelude::Local<'s, Option<(u64, station_3d::OfficeLayout, station_3d::ChibiLook)>>,
    preview_q: Query<'w, 's, Entity, With<station_3d::people::PreviewCastWorker>>,
    workers_q: Query<
        'w,
        's,
        (
            Entity,
            &'static mut station_3d::people::LiveSessionWorker,
            &'static mut station_3d::chibi::ChibiWorker,
            Option<&'static mut station_3d::NavWalker>,
            Option<&'static mut station_3d::WorkerLifecycle>,
            Option<&'static station_3d::ActivePropEntity>,
            Option<&'static station_3d::ActiveRoutine>,
            Option<&'static station_3d::DrillEvacuating>,
        ),
    >,
    subagents_q: Query<
        'w,
        's,
        (
            Entity,
            &'static mut station_3d::SubagentWorker,
            &'static station_3d::chibi::ChibiWorker,
        ),
        Without<station_3d::people::LiveSessionWorker>,
    >,
    dashes_q: Query<'w, 's, (Entity, &'static station_3d::TeamLineDash)>,
    screens_q: Query<
        'w,
        's,
        (
            &'static station_3d::desks::DeskScreen,
            &'static mut MeshMaterial3d<StandardMaterial>,
        ),
    >,
}

pub(super) fn fingerprint_sessions_for_3d(sessions: &[SessionCard]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    };
    mix(&(sessions.len() as u64).to_le_bytes());
    for s in sessions {
        mix(s.id.as_bytes());
        mix(s.agent.as_bytes());
        mix(s.project.as_bytes());
        mix(s.status.as_bytes());
        mix(&(s.desk as u64).to_le_bytes());
        if let Some(k) = s.tool_kind.as_deref() {
            mix(k.as_bytes());
        } else {
            mix(&[]);
        }
        if let Some(t) = s.tool.as_deref() {
            mix(t.as_bytes());
        } else {
            mix(&[]);
        }
        mix(&(s.git_dirty as u64).to_le_bytes());
        mix(&(s.subagents.len() as u64).to_le_bytes());
        for sub in &s.subagents {
            mix(sub.id.as_bytes());
            mix(sub.label.as_bytes());
            mix(sub.doing.as_bytes());
        }
    }
    h
}

pub(super) fn sync_live_sessions_to_3d(
    mut commands: Commands,
    ui: Res<UiState>,
    mut rack_telemetry: Option<ResMut<station_3d::ServerRackTelemetry>>,
    mut props_telemetry: Option<ResMut<station_3d::PropsLiveTelemetry>>,
    mut sync3d: LiveSync3dParams,
) {
    if let Some(ref mut rack) = rack_telemetry {
        rack.cpu_load = (ui.sys.cpu_pct / 100.0).clamp(0.0, 1.0);
    }
    if let Some(ref mut ptel) = props_telemetry {
        ptel.live_synced = true;
        ptel.desks.clear();
        for s in &ui.sessions {
            let warmth = match s.cache_warmth {
                CacheWarmth::Warm(mins) => (mins as f32 / 5.0).clamp(0.15, 1.0),
                CacheWarmth::Cold => 0.0,
                CacheWarmth::Unknown => -1.0,
            };
            ptel.desks.push(station_3d::DeskPropTelemetry {
                desk_index: s.desk,
                occupied: true,
                resting: s.status == "rest",
                ctx_pct: s.ctx_pct.clamp(0.0, 1.0),
                cache_warmth: warmth,
            });
        }
        ptel.dev_servers.clear();
        for srv in &ui.mac_drawer.dev_servers {
            let owner_desk = if srv.dir.is_empty() {
                None
            } else {
                ui.sessions
                    .iter()
                    .find(|s| !s.dir.is_empty() && s.dir.eq_ignore_ascii_case(&srv.dir))
                    .map(|s| s.desk)
            };
            ptel.dev_servers.push(station_3d::DevServerSpec {
                port: srv.ports.first().copied(),
                desk_index: owner_desk,
                alive: owner_desk.is_some(),
                cpu_pct: srv.cpu.max(0) as f32,
                label: srv.label.clone(),
            });
        }
    }
    let (Some(chibi_cache), Some(mut pal), Some(mut mats), Some(scr_mats)) = (
        sync3d.chibi_cache,
        sync3d.pal,
        sync3d.materials,
        sync3d.screen_mats,
    ) else {
        return;
    };
    let lay = sync3d.layout.map(|l| *l).unwrap_or(ui.layout);
    let sig = (fingerprint_sessions_for_3d(&ui.sessions), lay, ui.chibi_look);
    let world_fresh = chibi_cache.is_added() || !sync3d.preview_q.is_empty();
    if !world_fresh && *sync3d.last_sync_sig == Some(sig) {
        return;
    }
    *sync3d.last_sync_sig = Some(sig);

    let fallback_nav;
    let nav_ref: &station_3d::NavGraph = match sync3d.nav.as_deref() {
        Some(n) => n,
        None => {
            fallback_nav = station_3d::NavGraph::for_layout(lay);
            &fallback_nav
        }
    };
    sync3d.specs_buf.clear();
    sync3d
        .specs_buf
        .extend(ui.sessions.iter().map(|s| station_3d::LiveWorkerSpec {
            session_id: s.id.clone(),
            agent: s.agent.clone(),
            name: s.project.clone(),
            status: s.status.clone(),
            desk_hint: s.desk,
            tool_kind: s.tool_kind.clone(),
            tool_label: s.tool.clone(),
            git_dirty: s.git_dirty,
            subagents: s
                .subagents
                .iter()
                .map(|sub| station_3d::SubagentSpec {
                    id: sub.id.clone(),
                    label: sub.label.clone(),
                    doing: sub.doing.clone(),
                })
                .collect(),
        }));
    station_3d::people::sync_live_workers_and_screens(
        &mut commands,
        &chibi_cache,
        &mut pal,
        &mut mats,
        &scr_mats,
        nav_ref,
        lay,
        ui.chibi_look,
        &sync3d.specs_buf,
        &mut sync3d.scratch,
        &sync3d.preview_q,
        &mut sync3d.workers_q,
        &mut sync3d.subagents_q,
        &sync3d.dashes_q,
        &mut sync3d.screens_q,
    );
}

#[allow(clippy::type_complexity)]
pub(super) fn sync_portraits_to_ui_system(
    mut ui: ResMut<UiState>,
    i18n: Option<Res<station_ui::I18nStore>>,
    mut user_textures: Option<ResMut<bevy_egui::EguiUserTextures>>,
    mut studio: Option<ResMut<station_3d::PortraitStudio>>,
    mut images: Option<ResMut<Assets<Image>>>,
    workers_q: Query<(
        &station_3d::people::LiveSessionWorker,
        Option<&station_3d::ActiveRoutine>,
    )>,
) {
    for (w, routine) in &workers_q {
        let where_txt = routine.map(|r| {
            let (key, fallback) = match r.kind {
                station_3d::RoutineKind::ComNha | station_3d::RoutineKind::ComTrua => {
                    ("station.whereabouts.lunch", "Out for lunch")
                }
                station_3d::RoutineKind::Breaks | station_3d::RoutineKind::Teatime => {
                    ("station.whereabouts.pantry", "At pantry")
                }
                station_3d::RoutineKind::Outings => {
                    ("station.whereabouts.street", "Step out (street)")
                }
                station_3d::RoutineKind::Nhau => ("station.whereabouts.nhau", "Quán nhậu"),
                station_3d::RoutineKind::Payday => ("station.whereabouts.atm", "ATM queue"),
                station_3d::RoutineKind::Photobooth => {
                    ("station.whereabouts.photobooth", "Photo booth")
                }
                station_3d::RoutineKind::Pickleball => {
                    ("station.whereabouts.pickleball", "Pickleball court")
                }
                station_3d::RoutineKind::EvSwap => ("station.whereabouts.evSwap", "V-Green swap"),
                station_3d::RoutineKind::Billiards => {
                    ("station.whereabouts.billiards", "Billiards table")
                }
                station_3d::RoutineKind::Foosball => {
                    ("station.whereabouts.foosball", "Foosball table")
                }
                station_3d::RoutineKind::Karaoke => {
                    ("station.whereabouts.karaoke", "Karaoke booth")
                }
                station_3d::RoutineKind::Gaming => ("station.whereabouts.arcade", "Arcade cabinet"),
                station_3d::RoutineKind::Gatherings => {
                    ("station.whereabouts.meeting", "Meeting table")
                }
                station_3d::RoutineKind::Duty | station_3d::RoutineKind::Errands => {
                    ("station.whereabouts.chore", "Office chore")
                }
            };
            i18n.as_deref()
                .map(|tr| {
                    let s = tr.tr(key);
                    if s == key { fallback.to_owned() } else { s }
                })
                .unwrap_or_else(|| fallback.to_owned())
        });
        if let Some(card) = ui.sessions.iter_mut().find(|s| s.id == w.session_id) {
            card.whereabouts = where_txt;
        }
    }

    let live_ids: HashSet<String> = ui.sessions.iter().map(|s| s.id.clone()).collect();
    ui.session_logs.retain(|sid, _| live_ids.contains(sid));
    ui.portraits.headshots.retain(|sid, _| live_ids.contains(sid));

    let (Some(ut), Some(ps), Some(imgs)) = (
        user_textures.as_deref_mut(),
        studio.as_deref_mut(),
        images.as_deref_mut(),
    ) else {
        return;
    };
    if ui.view_mode != ViewMode::Mode3D {
        return;
    }

    let look = ui.chibi_look;
    let live_keys: HashSet<String> = live_ids
        .iter()
        .map(|id| station_3d::portrait_headshot_key(look, id))
        .collect();
    for h in ps.prune_headshots(imgs, &live_keys) {
        ut.remove_image(&h);
    }

    ps.queue_duo_cards(imgs);
    let sess_meta: Vec<(String, String, String)> = ui
        .sessions
        .iter()
        .map(|s| (s.id.clone(), s.agent.clone(), s.project.clone()))
        .collect();
    for (idx, (id, agent, project)) in sess_meta.into_iter().enumerate() {
        let key = station_3d::portrait_headshot_key(look, &id);
        let mut cfg = station_3d::chibi::ChibiConfig::for_agent(&agent, &project, idx);
        cfg.look = look;
        let handle = ps.queue_headshot(imgs, key.clone(), cfg, idx);
        if ps.is_headshot_ready(&key) {
            let tex_id = ut.image_id(&handle).unwrap_or_else(|| ut.add_image(handle));
            ui.portraits.headshots.insert(id, tex_id);
        }
    }
    if ps.is_card_ready(station_3d::ChibiLook::Pixar)
        && let Some(h) = ps.get_card(station_3d::ChibiLook::Pixar).cloned()
    {
        let tex_id = ut.image_id(&h).unwrap_or_else(|| ut.add_image(h));
        ui.portraits.pixar_card = Some(tex_id);
    }
    if ps.is_card_ready(station_3d::ChibiLook::Toy)
        && let Some(h) = ps.get_card(station_3d::ChibiLook::Toy).cloned()
    {
        let tex_id = ut.image_id(&h).unwrap_or_else(|| ut.add_image(h));
        ui.portraits.toy_card = Some(tex_id);
    }
}


pub(super) fn load_replay_range_into_state(
    data_dir: &std::path::Path,
    range: ReplayRange,
    rep: &mut station_3d::replay::ReplayState,
) {
    let now = now_ms();
    let (from, to) = match range {
        ReplayRange::H1 => (now.saturating_sub(3_600_000), now),
        ReplayRange::H3 => (now.saturating_sub(10_800_000), now),
        ReplayRange::Today => (now.saturating_sub(86_400_000), now),
        ReplayRange::Yesterday => (
            now.saturating_sub(172_800_000),
            now.saturating_sub(86_400_000),
        ),
    };
    let items = station_core::state::sessions::read_replay_range(data_dir, from, to);
    let events: Vec<station_3d::replay::ReplayEvent> = items
        .into_iter()
        .map(|it| {
            let sess_obj = it.m.get("s");
            let ev_obj = it.m.get("e");
            station_3d::replay::ReplayEvent {
                ts: it.t,
                session_id: sess_obj
                    .and_then(|s| s.get("id"))
                    .or_else(|| it.m.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                kind: it
                    .m
                    .get("k")
                    .and_then(Value::as_str)
                    .unwrap_or("ev")
                    .to_owned(),
                summary: ev_obj
                    .and_then(|e| e.get("label"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                agent: sess_obj
                    .and_then(|s| s.get("agent"))
                    .and_then(Value::as_str)
                    .unwrap_or("claude")
                    .to_owned(),
                project: sess_obj
                    .and_then(|s| s.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                status: sess_obj
                    .and_then(|s| s.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                tool: ev_obj
                    .and_then(|e| e.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                desk: sess_obj
                    .and_then(|s| s.get("desk"))
                    .and_then(Value::as_u64)
                    .map(|d| d as usize),
                event_type: ev_obj
                    .and_then(|e| e.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            }
        })
        .collect();
    rep.load_events(events);
}

pub(super) fn build_replay_heatmap(rep: &station_3d::replay::ReplayState, bins: usize) -> Vec<f32> {
    if rep.events.is_empty() || rep.end_ms <= rep.start_ms || bins == 0 {
        return vec![0.12; bins.max(16)];
    }
    let span = (rep.end_ms - rep.start_ms).max(1) as f64;
    let mut counts = vec![0u32; bins];
    for ev in &rep.events {
        let frac = (ev.ts.saturating_sub(rep.start_ms) as f64 / span).clamp(0.0, 0.9999);
        let idx = (frac * bins as f64) as usize;
        counts[idx.min(bins - 1)] += 1;
    }
    let peak = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    counts
        .into_iter()
        .map(|c| (c as f32 / peak).max(0.08))
        .collect()
}

pub(super) fn sync_replay_ui_readout(rep: &station_3d::replay::ReplayState, ui: &mut UiState) {
    ui.replay_active = rep.active;
    ui.replay_playing = rep.playing;
    if rep.end_ms > rep.start_ms {
        let span = (rep.end_ms - rep.start_ms) as f32;
        ui.replay_progress =
            (rep.cursor_ms.saturating_sub(rep.start_ms) as f32 / span).clamp(0.0, 1.0);
        ui.replay_time_label = format_hhmm_ms(rep.cursor_ms);
        ui.replay_span_label = format!(
            "{} – {}",
            format_hhmm_ms(rep.start_ms),
            format_hhmm_ms(rep.end_ms)
        );
    }
}

pub(super) fn weather_desc_for_code(code: u32) -> &'static str {
    match code {
        0 => "Clear",
        1..=2 => "Partly cloudy",
        3 => "Cloudy",
        4..=48 => "Fog",
        49..=57 => "Drizzle",
        58..=67 => "Rain",
        68..=77 => "Snow",
        78..=82 => "Showers",
        _ => "Storm",
    }
}

pub(super) fn apply_weather_to_state(
    code: u32,
    temp_c: f32,
    life: &mut station_3d::life::OfficeLifeState,
    ui: &mut UiState,
) {
    life.apply_open_meteo(code, temp_c);
    ui.weather_temp_c = temp_c.round() as i32;
    ui.weather_desc = weather_desc_for_code(code).to_owned();
}

pub(super) struct WeatherInFlightGuard(pub(super) Arc<std::sync::atomic::AtomicBool>);

impl Drop for WeatherInFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Non-blocking Open-Meteo fetch (5s timeout, offline-safe, zero `powershell.exe` spawns).
/// Deduplicates concurrent requests with an `AtomicBool` in-flight guard and reuses the
/// existing `tokio::runtime::Handle` when running `InProcess`.
pub(super) fn spawn_open_meteo_fetch(
    city_code: String,
    tx: mpsc::Sender<BridgeAsyncResult>,
    in_flight: Arc<std::sync::atomic::AtomicBool>,
    runtime_handle: Option<tokio::runtime::Handle>,
) -> bool {
    let coords = station_3d::life::VN_WEATHER_CITIES
        .iter()
        .find(|(code, _, _, _)| code.eq_ignore_ascii_case(&city_code))
        .map(|(_, _, lat, lon)| (*lat, *lon));
    let Some((lat, lon)) = coords else {
        return false;
    };
    if in_flight
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .is_err()
    {
        return false;
    }

    let fut = async move {
        let _guard = WeatherInFlightGuard(in_flight);
        let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
        else {
            return;
        };
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code&timezone=auto"
        );
        let Ok(resp) = client.get(url).send().await else {
            return;
        };
        let Ok(val) = resp.json::<Value>().await else {
            return;
        };
        let Some(cur) = val.get("current") else {
            return;
        };
        let Some(code) = cur.get("weather_code").and_then(Value::as_u64) else {
            return;
        };
        let Some(temp) = cur.get("temperature_2m").and_then(Value::as_f64) else {
            return;
        };
        let _ = tx.try_send(BridgeAsyncResult::WeatherFetched {
            code: code as u32,
            temp_c: temp as f32,
        });
    };

    if let Some(rt) = runtime_handle {
        rt.spawn(fut);
        true
    } else {
        let spawned = std::thread::Builder::new()
            .name("station-open-meteo".to_owned())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    drop(fut);
                    return;
                };
                rt.block_on(fut);
            });
        spawned.is_ok()
    }
}

pub(super) fn is_last_weekday_of_month(date: chrono::NaiveDate) -> bool {
    let wd = date.weekday().num_days_from_sunday();
    if wd == 0 || wd == 6 {
        return false;
    }
    let month = date.month();
    let mut cur = date;
    while let Some(next) = cur.succ_opt() {
        if next.month() != month {
            break;
        }
        let nwd = next.weekday().num_days_from_sunday();
        if (1..=5).contains(&nwd) {
            return false;
        }
        cur = next;
    }
    true
}

pub(super) fn sync_wall_clock_to_cast_and_altar(
    now: chrono::NaiveDateTime,
    clock: Option<&mut station_3d::CastClock>,
    staff: Option<&mut station_3d::StaffCastState>,
    altar: Option<&mut station_3d::AltarState>,
) {
    let date = now.date();
    let minutes = now.hour() * 60 + now.minute();
    let weekday = date.weekday().num_days_from_sunday() as u8;
    let day_of_month = date.day() as u8;
    let last_wd = is_last_weekday_of_month(date);
    let workday = station_3d::life_systems::is_workday(date.year(), date.month(), date.day());
    let day_index = date.num_days_from_ce().max(1) as u32;

    if let Some(c) = clock {
        c.minutes = minutes;
        c.weekday = weekday;
        c.day_of_month = day_of_month;
        c.is_last_weekday_of_month = last_wd;
        c.is_workday = workday;
        c.day_index = day_index;
    }
    if let Some(st) = staff {
        st.clock_minutes = minutes;
    }
    if let Some(al) = altar {
        al.date_ymd = (date.year(), date.month(), date.day());
    }
}

pub(super) fn apply_replay_snapshot_to_ui(rep: &station_3d::replay::ReplayState, ui: &mut UiState) {
    sync_replay_ui_readout(rep, ui);
    if !rep.active || rep.events.is_empty() {
        return;
    }
    ui.sessions = rep
        .snapshot
        .sessions
        .iter()
        .map(|s| SessionCard {
            id: s.id.clone(),
            agent: s.agent.clone(),
            project: s.project.clone(),
            status: normalize_status(&s.status).to_owned(),
            last_prompt: s.last_summary.clone(),
            tool: s.tool.clone(),
            tool_kind: s.tool.clone(),
            desk: s.desk,
            ..Default::default()
        })
        .collect();
    ui.feed = rep
        .events
        .iter()
        .filter(|e| e.ts <= rep.cursor_ms)
        .rev()
        .take(80)
        .map(|e| {
            let kind = if !e.event_type.is_empty() {
                normalize_feed_kind(&e.event_type)
            } else {
                normalize_feed_kind(&e.kind)
            };
            let is_fail = e.event_type == "fail" || e.event_type == "testfail";
            FeedEntry {
                session_id: e.session_id.clone(),
                ts_label: format_hhmm_ms(e.ts),
                agent: if e.project.is_empty() {
                    e.agent.clone()
                } else {
                    e.project.clone()
                },
                kind: kind.to_owned(),
                message: e.summary.clone(),
                level: if is_fail { "err" } else { "info" }.to_owned(),
                attention: is_fail || e.event_type == "wait",
            }
        })
        .collect();
}

pub(super) fn sync_demo_sessions_to_ui(demo: &station_3d::DemoSimState, ui: &mut UiState) {
    ui.sessions = demo
        .sessions
        .iter()
        .map(|s| SessionCard {
            id: s.id.clone(),
            agent: s.agent.clone(),
            project: s.name.clone(),
            dir: s.dir.clone(),
            status: normalize_status(&s.status).to_owned(),
            model: "claude-opus-5-5".to_owned(),
            last_prompt: s.last_prompt.clone(),
            tool: s.tool_label.clone(),
            tool_kind: s.tool_kind.clone(),
            desk: s.desk,
            cost_usd: s.cost_usd,
            tokens: s.ctx_tokens,
            ctx_pct: if s.ctx_max > 0 {
                (s.ctx_tokens as f32 / s.ctx_max as f32).clamp(0.0, 1.0)
            } else {
                0.0
            },
            subagents: s
                .subagents
                .iter()
                .map(|sub| station_ui::state::SubagentItem {
                    id: sub.id.clone(),
                    label: sub.kind.clone(),
                    doing: sub.desc.clone(),
                })
                .collect(),
            ..Default::default()
        })
        .collect();
}

#[allow(clippy::too_many_arguments)]
pub(super) fn step_demo_simulation_system(
    time: Res<Time>,
    mut ui: ResMut<UiState>,
    mut demo: Option<ResMut<station_3d::DemoSimState>>,
    mut postbox: Option<ResMut<station_3d::PostboxState>>,
    mut incidents: Option<ResMut<station_3d::IncidentState>>,
    mut tests_board: Option<ResMut<station_3d::TestsBoardState>>,
    mut rocket_queue: Option<ResMut<station_3d::RocketLaunchQueue>>,
    mut cast_events: Option<ResMut<station_3d::CastEvents>>,
) {
    let Some(demo) = demo.as_deref_mut() else {
        return;
    };
    if !ui.demo_running || !demo.active || ui.replay_active {
        return;
    }
    let emitted = demo.tick(time.delta_secs());
    if !emitted.is_empty() || ui.sessions.len() != demo.sessions.len() {
        sync_demo_sessions_to_ui(demo, &mut ui);
    }
    for ev in &emitted {
        let is_fail = ev.event_type == "fail" || ev.event_type == "testfail";
        let ts_label = ui.clock_label.clone();
        ui.feed.insert(
            0,
            FeedEntry {
                session_id: ev.session_id.clone(),
                ts_label,
                agent: ev.project.clone(),
                kind: normalize_feed_kind(&ev.event_type).to_owned(),
                message: ev.label.clone(),
                level: if is_fail { "err" } else { "info" }.to_owned(),
                attention: is_fail || ev.event_type == "wait",
            },
        );
        if ui.feed.len() > 80 {
            ui.feed.truncate(80);
        }
        match ev.event_type.as_str() {
            "commit" => {
                if let Some(pb) = postbox.as_deref_mut() {
                    pb.on_commit();
                }
            }
            "push" => {
                if let Some(pb) = postbox.as_deref_mut() {
                    pb.on_push();
                }
                if let Some(rq) = rocket_queue.as_deref_mut() {
                    rq.pending = true;
                }
            }
            "deploy" => {
                if let Some(rq) = rocket_queue.as_deref_mut() {
                    rq.pending = true;
                }
            }
            "release" => {
                if let Some(ce) = cast_events.as_deref_mut() {
                    ce.release_tag = Some(ev.label.clone());
                }
            }
            "fail" => {
                if let Some(inc) = incidents.as_deref_mut() {
                    inc.record_failure();
                }
            }
            "test" => {
                if let Some(tb) = tests_board.as_deref_mut() {
                    tb.set_row(ev.desk, station_3d::TestRunStatus::Running);
                }
            }
            "testok" => {
                if let Some(tb) = tests_board.as_deref_mut() {
                    tb.set_row(ev.desk, station_3d::TestRunStatus::Pass);
                }
            }
            "testfail" => {
                if let Some(tb) = tests_board.as_deref_mut() {
                    tb.set_row(ev.desk, station_3d::TestRunStatus::Fail);
                }
            }
            _ => {}
        }
    }
    if let Some(ce) = cast_events.as_deref_mut() {
        let (pct, chg) = station_3d::demo_battery(demo.sim_secs / 60.0);
        ce.battery_present = true;
        ce.battery_pct = pct;
        ce.battery_charging = chg;
    }
}

#[derive(SystemParam)]
pub(super) struct LifeWorldDataParams<'w, 's> {
    ui: Option<Res<'w, UiState>>,
    life: Option<Res<'w, station_3d::life::OfficeLifeState>>,
    cast_clock: Option<ResMut<'w, station_3d::CastClock>>,
    staff_cast: Option<ResMut<'w, station_3d::StaffCastState>>,
    altar: Option<ResMut<'w, station_3d::AltarState>>,
    trophies: Option<ResMut<'w, station_3d::TrophiesShelfState>>,
    strips: Option<ResMut<'w, station_3d::PhotostripsState>>,
    pal: Option<ResMut<'w, WorldPalette>>,
    images: Option<ResMut<'w, Assets<Image>>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    q_strips: Query<'w, 's, (&'static station_3d::PhotostripSlot, &'static mut Visibility)>,
}

pub(super) const WEATHER_POLL_INTERVAL_SECS: f32 = 900.0; // 15 minutes

pub(super) fn sync_life_world_data_system(
    time: Res<Time>,
    bridge: Res<LiveServerBridge>,
    mut params: LifeWorldDataParams,
    mut elapsed: bevy::prelude::Local<f32>,
    mut initialized: bevy::prelude::Local<bool>,
    mut weather_elapsed: bevy::prelude::Local<f32>,
    mut weather_started: bevy::prelude::Local<bool>,
) {
    let dt = time.delta_secs();
    let live_net = bridge.is_live_net();

    // Startup + 15-minute Open-Meteo weather refresh (strictly gated on live_net)
    if live_net {
        *weather_elapsed += dt;
        if !*weather_started || *weather_elapsed >= WEATHER_POLL_INTERVAL_SECS {
            let city_code = params
                .life
                .as_deref()
                .map(|l| l.weather_city.clone())
                .or_else(|| {
                    params
                        .ui
                        .as_deref()
                        .map(|u| station_3d::life::weather_city_display(&u.weather_city).0)
                })
                .unwrap_or_default();
            if city_code.is_empty() {
                *weather_started = true;
                *weather_elapsed = 0.0;
            } else if spawn_open_meteo_fetch(
                city_code,
                bridge.async_tx.clone(),
                bridge.weather_fetch_in_flight.clone(),
                bridge.runtime_handle(),
            ) {
                *weather_started = true;
                *weather_elapsed = 0.0;
            }
        }
    }

    let world_rebuilt = params.pal.as_ref().is_some_and(|p| p.is_added());
    if world_rebuilt {
        if let Some(st) = params.strips.as_deref_mut() {
            st.mark_world_rebuilt();
        }
        if let Some(tr) = params.trophies.as_deref_mut() {
            tr.needs_sync = true;
            tr.dirty = true;
        }
    }

    *elapsed += dt;
    if *initialized && !world_rebuilt && *elapsed < 5.0 {
        return;
    }
    *initialized = true;
    *elapsed = 0.0;

    // Throttled live wall-clock sync for CastClock, StaffCastState, and AltarState
    let in_replay = params.ui.as_deref().is_some_and(|u| u.replay_active);
    if live_net && !in_replay {
        sync_wall_clock_to_cast_and_altar(
            Local::now().naive_local(),
            params.cast_clock.as_deref_mut(),
            params.staff_cast.as_deref_mut(),
            params.altar.as_deref_mut(),
        );
    }

    if let Some(tr) = params.trophies.as_deref_mut() {
        let totals_path = bridge.data_dir.join("totals.json");
        tr.load_from_totals_json(&totals_path);
    }
    if let Some(st) = params.strips.as_deref_mut() {
        let shots_dir = bridge.data_dir.join("shots");
        if let (Some(pal), Some(imgs), Some(mats)) = (
            params.pal.as_deref_mut(),
            params.images.as_deref_mut(),
            params.materials.as_deref_mut(),
        ) {
            station_3d::sync_photostrips_from_shots_dir(
                &shots_dir,
                st,
                pal,
                imgs,
                mats,
                &mut params.q_strips,
            );
        } else {
            st.scan_shots_dir(&shots_dir);
        }
    }
}

pub(super) fn project_replay_world_effects(
    rep: &station_3d::replay::ReplayState,
    life: Option<&mut station_3d::life::OfficeLifeState>,
    incidents: Option<&mut station_3d::IncidentState>,
) {
    if !rep.active {
        return;
    }
    let inc_active = rep.snapshot.incident_active;
    if let Some(l) = life {
        l.incident_active = inc_active;
    }
    if let Some(inc) = incidents {
        if inc_active {
            inc.incident_until = inc.sim_secs + 1.0;
        } else {
            inc.incident_until = 0.0;
        }
    }
}

pub(super) fn clear_replay_world_effects(
    life: Option<&mut station_3d::life::OfficeLifeState>,
    incidents: Option<&mut station_3d::IncidentState>,
) {
    if let Some(l) = life {
        l.incident_active = false;
    }
    if let Some(inc) = incidents {
        inc.incident_until = 0.0;
    }
}

pub(super) fn step_replay_system(
    time: Res<Time>,
    mut ui: ResMut<UiState>,
    mut replay: Option<ResMut<station_3d::replay::ReplayState>>,
    mut life: Option<ResMut<station_3d::life::OfficeLifeState>>,
    mut incidents: Option<ResMut<station_3d::IncidentState>>,
) {
    let Some(rep) = replay.as_deref_mut() else {
        return;
    };
    if rep.active {
        if rep.playing {
            rep.step(time.delta_secs());
            apply_replay_snapshot_to_ui(rep, &mut ui);
        }
        project_replay_world_effects(rep, life.as_deref_mut(), incidents.as_deref_mut());
    }
}

