use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn try_handle(
    action: UiAction,
    commands: &mut Commands,
    ui: &mut UiState,
    i18n: &mut I18nStore,
    bridge: &mut LiveServerBridge,
    world_params: &mut WorldActionParams,
    tray_params: &mut TrayActionParams,
    aux: &mut AuxActionParams,
    quality: &mut Option<ResMut<station_3d::OfficeQualityState>>,
    has_world: bool,
    pending_op: &mut PendingWorldOp,
) -> Result<(), UiAction> {
    let _ = (&commands, &ui, &i18n, &bridge, &world_params, &tray_params, &aux, &quality, has_world, &pending_op);
    match action {
            UiAction::DecidePermission { id, decision } => {
                let Some(parsed) = parse_ui_perm_decision(&decision) else {
                    return Ok(());
                };
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/perm",
                            body: json!({ "id": id, "choice": decision, "decision": decision }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            office.resolve_hold(&id, parsed);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("station.approval"), i18n.tr("perm.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
                let done_key = match decision.as_str() {
                    "allow" => "perm.done.allow",
                    "always" => "perm.done.always",
                    "deny" => "perm.done.deny",
                    _ => "perm.sent",
                };
                ui.push_toast(i18n.tr("station.approval"), i18n.tr(done_key));
            }
            UiAction::SubmitAskAnswers { id, answers } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/perm",
                            body: json!({
                                "id": id,
                                "choice": "answer",
                                "answers": Value::Object(answers),
                            }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            office.resolve_hold(&id, PermDecision::Answers(answers));
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("station.approval"), i18n.tr("perm.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
                ui.push_toast(i18n.tr("station.approval"), i18n.tr("perm.done.answer"));
            }
            UiAction::DecidePlan {
                id,
                approve,
                feedback,
            } => {
                let choice = if approve { "approve" } else { "revise" };
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/perm",
                            body: json!({
                                "id": id,
                                "choice": choice,
                                "note": feedback,
                            }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            let dec = if approve {
                                PermDecision::Allow
                            } else {
                                PermDecision::Deny { reason: feedback }
                            };
                            office.resolve_hold(&id, dec);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("station.approval"), i18n.tr("perm.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
                let done_key = if approve {
                    "perm.done.approve"
                } else {
                    "perm.done.revise"
                };
                ui.push_toast(i18n.tr("station.approval"), i18n.tr(done_key));
            }
            UiAction::SkipHold(id) => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/perm",
                            body: json!({ "id": id, "choice": "skip" }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            office.cancel_hold(&id);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("station.approval"), i18n.tr("perm.unreachable"));
                        return Ok(());
                    }
                }
                ui.push_toast(i18n.tr("station.approval"), i18n.tr("perm.done.skip"));
            }
            UiAction::DecideDenied { id, retry } => {
                let op = if retry { "retry" } else { "keep" };
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/denied",
                            body: json!({ "id": id, "op": op }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            let dec = if retry {
                                PermDecision::Retry
                            } else {
                                PermDecision::Keep
                            };
                            office.resolve_hold(&id, dec);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.deny.title"), i18n.tr("perm.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
                let msg = if retry {
                    i18n.tr("chat.deny.retried")
                } else {
                    i18n.tr("chat.deny.kept")
                };
                ui.push_toast(i18n.tr("chat.deny.title"), msg);
            }
            UiAction::LoopStop { session_id } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/loop",
                            body: json!({ "stop": session_id }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            office.loops.stop(&session_id, now_ms());
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.loop.title"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                ui.push_toast(i18n.tr("chat.loop.title"), i18n.tr("chat.loop.stopping"));
            }
            UiAction::LoopHint { session_id, hint } => {
                let clean = station_core::redact::redact(hint.trim());
                if clean.is_empty() {
                    return Ok(());
                }
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/loop",
                            body: json!({ "sid": session_id, "hint": clean }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            office.loops.hint(&session_id, &clean);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.loop.title"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                ui.push_toast(i18n.tr("chat.loop.title"), i18n.tr("chat.loop.hintSent"));
            }
            UiAction::CiFix { id } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/ci",
                            body: json!({ "id": id }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let ci_info = app_state.office.lock().ok().and_then(|office| {
                            let ci = office
                                .chat
                                .by_id(&id)
                                .filter(|m| m.kind == "ci")
                                .and_then(|m| m.ci.clone())?;
                            let wf = ci
                                .get("wf")
                                .and_then(Value::as_str)
                                .unwrap_or("CI")
                                .to_owned();
                            let branch = ci
                                .get("branch")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let url = ci
                                .get("url")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let sid = ci
                                .get("sid")
                                .or_else(|| ci.get("sess"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let dir = ci
                                .get("dir")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let busy = !sid.is_empty()
                                && office.sessions.get(&sid).is_some_and(|s| s.status != "rest");
                            Some((wf, branch, url, sid, dir, busy))
                        });
                        if let Some((wf, branch, url, sid, dir, busy)) = ci_info {
                            let prompt = format!("Fix failing {wf} on branch {branch} ({url})");
                            let ts = now_ms();
                            if busy || runtime_handle.is_none() || dir.is_empty() {
                                if let Ok(mut q) = app_state.steer_queue.lock() {
                                    q.enqueue(
                                        station_core::state::steer::QueuedSteer {
                                            key: if sid.is_empty() { id.clone() } else { sid.clone() },
                                            sid: (!sid.is_empty()).then_some(sid),
                                            dir: (!dir.is_empty()).then_some(dir),
                                            agent: "claude".to_owned(),
                                            text: prompt,
                                            name: wf,
                                            at: ts,
                                        },
                                        ts,
                                    );
                                }
                                if let Ok(mut office) = app_state.office.lock() {
                                    office.chat.set_ci(&id, json!({ "fix": "note" }));
                                    let _ = office.save_chat();
                                }
                            } else if let Some(rt) = runtime_handle {
                                let tasks = app_state.tasks.clone();
                                let req = station_core::state::tasks::TaskStartRequest {
                                    dir,
                                    text: prompt,
                                    agent: "claude".to_owned(),
                                    model: String::new(),
                                    fork: false,
                                };
                                rt.spawn(async move {
                                    let _ = station_core::state::tasks::start_and_spawn(
                                        tasks, req, ts, None,
                                    );
                                });
                                if let Ok(mut office) = app_state.office.lock() {
                                    office.chat.set_ci(&id, json!({ "fix": "sent" }));
                                    let _ = office.save_chat();
                                }
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.ci.title"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                ui.push_toast(i18n.tr("chat.ci.title"), i18n.tr("chat.ci.sent"));
            }
            UiAction::CiDismiss { id } => {
                bridge.dismissed_ci_ids.insert(id.clone());
                if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend {
                    if let Ok(mut office) = app_state.office.lock() {
                        office.chat.set_ci(&id, json!({ "state": "over" }));
                        let _ = office.save_chat();
                    }
                } else if let BridgeBackend::AttachedHttp { action_tx, .. } = &bridge.backend {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/ci",
                        body: json!({ "id": id, "op": "dismiss" }),
                        refresh: RefreshKind::Chat,
                        launch_toast_label: None,
                    });
                }
            }
            UiAction::FetchSessionLog(session_id) => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::FetchLog { session_id });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    let (tp, sess_agent, ag_brain_dir, claude_projects_dir, feed_fallback) = {
                        let office = app_state.office.lock().unwrap_or_else(|e| e.into_inner());
                        let sess = office.sessions.get(&session_id);
                        let tp = sess.and_then(|s| s.transcript_path.clone());
                        let ag = sess.map(|s| s.agent.clone()).unwrap_or_default();
                        let fb: Vec<SessionLogItem> = office
                            .feed
                            .iter()
                            .filter(|f| f.sess == session_id)
                            .map(|f| SessionLogItem {
                                role: if f.kind == "prompt" { "user" } else { "tool" }.to_owned(),
                                text: f.label.clone(),
                                ts: format_hhmm_ms(f.ts),
                                tool_type: Some(f.kind.clone()),
                            })
                            .collect();
                        let brain_dir = app_state
                            .ag_watcher
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .brain_dir()
                            .to_path_buf();
                        let projects_dir = app_state.claude_dir.join("projects");
                        (tp, ag, brain_dir, projects_dir, fb)
                    };
                    let async_tx = bridge.async_tx.clone();
                    let sid = session_id.clone();
                    std::thread::spawn(move || {
                        let is_antigravity =
                            sess_agent == "antigravity" || sid.starts_with("antigravity:");
                        let is_opencode = sess_agent == "opencode" || sid.starts_with("opencode:");
                        let is_codex = sess_agent == "codex" || sid.starts_with("codex:");
                        let loaded: Vec<SessionLogItem> = if is_antigravity {
                            station_core::store::antigravity_runs::read_antigravity_transcript(
                                &ag_brain_dir,
                                &sid,
                                120,
                            )
                            .into_iter()
                            .map(|m| SessionLogItem {
                                role: m.role,
                                text: m.text,
                                ts: String::new(),
                                tool_type: None,
                            })
                            .collect()
                        } else if is_opencode {
                            tp.as_deref()
                                .map(|path| {
                                    station_core::store::antigravity_runs::read_opencode_history(
                                        path, 120,
                                    )
                                    .into_iter()
                                    .map(|m| SessionLogItem {
                                        role: m.role,
                                        text: m.text,
                                        ts: String::new(),
                                        tool_type: None,
                                    })
                                    .collect()
                                })
                                .unwrap_or_default()
                        } else if is_codex {
                            tp.as_deref()
                                .map(|path| {
                                    let codex_root =
                                        station_core::store::codex_history::codex_home_dir();
                                    let hist =
                                        station_core::store::codex_history::read_codex_history_verified(
                                            path,
                                            &codex_root,
                                            sid.strip_prefix("codex:"),
                                            120,
                                        );
                                    hist.into_iter()
                                        .map(|m| SessionLogItem {
                                            role: m.role,
                                            text: m.text,
                                            ts: String::new(),
                                            tool_type: None,
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        } else {
                            let res = if let Some(path) = tp.as_deref() {
                                station_core::store::transcripts::read_structured_log_path(
                                    path, None, true, 120,
                                )
                            } else {
                                station_core::store::transcripts::read_structured_log(
                                    &claude_projects_dir,
                                    &sid,
                                    None,
                                    true,
                                    120,
                                )
                            };
                            res.ok()
                                .map(|r| {
                                    r.items
                                        .into_iter()
                                        .filter(|it| !it.text.trim().is_empty())
                                        .map(|it| SessionLogItem {
                                            role: it.role,
                                            text: it.text,
                                            ts: if it.ts > 0 {
                                                format_hhmm_ms(it.ts)
                                            } else {
                                                String::new()
                                            },
                                            tool_type: it.kind,
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        let items = if loaded.is_empty() {
                            feed_fallback
                        } else {
                            loaded
                        };
                        let _ = async_tx.try_send(BridgeAsyncResult::SessionLog {
                            session_id: sid,
                            items,
                        });
                    });
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(
                        i18n.tr("ui.sessionDrawer.chat"),
                        i18n.tr("drawer.chatUnreadable"),
                    );
                }
            },
            UiAction::AddSessionPin { session_id, text } => match &bridge.backend {
                BridgeBackend::AttachedHttp { action_tx, .. } => {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/pins",
                        body: json!({ "id": session_id, "op": "add", "text": text }),
                        refresh: RefreshKind::Live,
                        launch_toast_label: None,
                    });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    if let Ok(mut office) = app_state.office.lock() {
                        let _ = office.add_pin(&session_id, &text);
                        ui.session_pins = office.pins.clone();
                    }
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(i18n.tr("drawer.pins.tab"), i18n.tr("drawer.unreachable"));
                }
            },
            UiAction::RemoveSessionPin { session_id, index } => match &bridge.backend {
                BridgeBackend::AttachedHttp { action_tx, .. } => {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/pins",
                        body: json!({ "id": session_id, "op": "del", "pin": index }),
                        refresh: RefreshKind::Live,
                        launch_toast_label: None,
                    });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    if let Ok(mut office) = app_state.office.lock() {
                        let _ = office.remove_pin(&session_id, index);
                        ui.session_pins = office.pins.clone();
                    }
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(i18n.tr("drawer.pins.tab"), i18n.tr("drawer.unreachable"));
                }
            },
            UiAction::FetchSessionUndo(session_id) => {
                ui.session_undo = Some(SessionUndoView {
                    session_id: session_id.clone(),
                    loading: true,
                    ..Default::default()
                });
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchUndo { session_id });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(office) = app_state.office.lock() {
                            let plan = office.undo.plan(&session_id);
                            ui.session_undo = Some(undo_view_from_plan(&session_id, plan));
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.session_undo = Some(SessionUndoView {
                            session_id,
                            loading: false,
                            error: Some(i18n.tr("drawer.unreachable")),
                            ..Default::default()
                        });
                    }
                }
            }
            UiAction::ApplySessionUndo { session_id, files } => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::ApplyUndo { session_id, files });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    if let Ok(mut office) = app_state.office.lock() {
                        if office
                            .sessions
                            .get(&session_id)
                            .is_some_and(|s| s.status != "rest")
                        {
                            ui.session_undo = Some(SessionUndoView {
                                session_id,
                                loading: false,
                                error: Some("busy".to_owned()),
                                ..Default::default()
                            });
                            return Ok(());
                        }
                        let res =
                            office
                                .undo
                                .apply_filtered(&session_id, now_ms(), Some(&files));
                        ui.session_undo = Some(SessionUndoView {
                            session_id,
                            loading: false,
                            done_files: res
                                .done
                                .into_iter()
                                .map(|s| (s.file, s.action))
                                .collect(),
                            backup_dir: res.after,
                            ..Default::default()
                        });
                    }
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(i18n.tr("drawer.undo.btn"), i18n.tr("drawer.unreachable"));
                }
            },
            UiAction::TellClaudeUndo { session_id, files } => {
                let joined = files.join(", ");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/undo",
                            body: json!({ "id": session_id, "op": "tell", "files": joined }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let ts = now_ms();
                        let note = format!("Heads up: reverted files from your last turn: {joined}");
                        let (is_busy, cwd, agent, name) = app_state
                            .office
                            .lock()
                            .ok()
                            .and_then(|o| {
                                o.sessions.get(&session_id).map(|s| {
                                    (
                                        s.status != "rest",
                                        s.cwd.clone(),
                                        s.agent.clone(),
                                        s.name.clone(),
                                    )
                                })
                            })
                            .unwrap_or_else(|| {
                                (false, String::new(), "claude".to_owned(), session_id.clone())
                            });
                        if !is_busy
                            && !cwd.is_empty()
                            && let Some(rt) = runtime_handle
                        {
                            let tasks = app_state.tasks.clone();
                            let req = station_core::state::tasks::TaskStartRequest {
                                dir: cwd,
                                text: note,
                                agent: if agent.is_empty() {
                                    "claude".to_owned()
                                } else {
                                    agent
                                },
                                model: String::new(),
                                fork: false,
                            };
                            rt.spawn(async move {
                                let _ = station_core::state::tasks::start_and_spawn(
                                    tasks, req, ts, None,
                                );
                            });
                        } else if let Ok(mut q) = app_state.steer_queue.lock() {
                            q.enqueue(
                                station_core::state::steer::QueuedSteer {
                                    key: session_id.clone(),
                                    sid: Some(session_id),
                                    dir: (!cwd.is_empty()).then_some(cwd),
                                    agent,
                                    text: note,
                                    name,
                                    at: ts,
                                },
                                ts,
                            );
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("drawer.undo.btn"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                ui.push_toast(i18n.tr("drawer.undo.btn"), i18n.tr("drawer.undo.told"));
            }
            UiAction::RewritePrompt { text, lang, target } => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::RewritePrompt { text, lang, target });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    let rewriter = app_state.rewriter.clone();
                    let work_dir = app_state.data_dir.join("rewrite");
                    let async_tx = bridge.async_tx.clone();
                    std::thread::spawn(move || {
                        let res = station_core::store::rewrite::Rewriter::execute_blocking(
                            rewriter,
                            work_dir,
                            text,
                            lang,
                            0,
                            now_ms(),
                        );
                        let out = if res.ok {
                            Ok(res.text.unwrap_or_default())
                        } else {
                            Err(res.code.unwrap_or("rewrite failed").to_owned())
                        };
                        let _ = async_tx.try_send(BridgeAsyncResult::RewriteResult {
                            target,
                            res: out,
                        });
                    });
                }
                BridgeBackend::BindError { .. } => {
                    if target == RewriteTarget::Compose {
                        ui.compose_rewriting = false;
                    }
                    ui.push_toast(i18n.tr("chat.coach.label"), i18n.tr("drawer.unreachable"));
                }
            },
            UiAction::SteerSession { session_id, text } => {
                let clean: String = station_core::redact::redact(text.trim())
                    .chars()
                    .take(2000)
                    .collect();
                if clean.is_empty() {
                    return Ok(());
                }
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/tasks/steer",
                            body: json!({ "sid": session_id, "text": clean }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let ts = now_ms();
                        let (cwd, agent, name, inbox) = app_state
                            .office
                            .lock()
                            .ok()
                            .and_then(|o| {
                                o.sessions.get(&session_id).map(|s| {
                                    (
                                        s.cwd.clone(),
                                        s.agent.clone(),
                                        s.name.clone(),
                                        s.inbox.clone(),
                                    )
                                })
                            })
                            .unwrap_or_else(|| {
                                (
                                    String::new(),
                                    "claude".to_owned(),
                                    session_id.clone(),
                                    None,
                                )
                            });
                        let can_deliver_now = if agent == "claude"
                            && let Some(ib) = inbox.as_deref()
                        {
                            let inbound = station_core::state::steer::inbound_from(
                                Some(app_state.claude_dir.as_path()),
                                (!cwd.is_empty()).then(|| std::path::Path::new(cwd.as_str())),
                            );
                            let sock_ok = station_core::state::steer::is_socket_path(ib);
                            station_core::state::steer::steerable(Some(ib), "", inbound, sock_ok).ok
                        } else {
                            false
                        };
                        let queued = station_core::state::steer::QueuedSteer {
                            key: session_id.clone(),
                            sid: Some(session_id),
                            dir: (!cwd.is_empty()).then_some(cwd),
                            agent,
                            text: clean.clone(),
                            name: name.clone(),
                            at: ts,
                        };
                        if can_deliver_now
                            && let (Some(ib), Some(rt)) = (inbox, runtime_handle)
                        {
                            let state_arc = Arc::clone(app_state);
                            rt.spawn(async move {
                                if !station_core::state::steer::deliver(&ib, &clean, 3000).await
                                    && let Ok(mut q) = state_arc.steer_queue.lock()
                                {
                                    q.enqueue(queued, ts);
                                }
                            });
                        } else if let Ok(mut q) = app_state.steer_queue.lock() {
                            q.enqueue(queued, ts);
                        }
                        ui.push_toast(
                            i18n.tr("chat.steer.btn"),
                            i18n.tr_vars("chat.steer.sent", &[("name", &name)]),
                        );
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.steer.btn"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Pop);
                }
            }
            UiAction::StopSessionTask { session_id } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/tasks/stop",
                            body: json!({ "id": session_id }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/loop",
                            body: json!({ "stop": session_id }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let (bg_job_id, stopped_rec, bg_cb) = {
                            let mut tasks =
                                app_state.tasks.lock().unwrap_or_else(|e| e.into_inner());
                            let tid = tasks
                                .of_sid(&session_id)
                                .map(|r| r.id.clone())
                                .unwrap_or_else(|| session_id.clone());
                            let (_, jid, rec, cb) = tasks.stop_with_meta(&tid);
                            (jid, rec, cb)
                        };
                        if let Some(jid) = bg_job_id
                            && let Some(rt) = runtime_handle
                        {
                            rt.spawn(async move {
                                let _ = tokio::task::spawn_blocking(move || {
                                    if let Some(cli) =
                                        station_core::state::tasks::resolve_agent_cli("claude")
                                    {
                                        station_core::state::bg_sessions::stop_claude_bg_with_args(
                                            &cli.file,
                                            &cli.args,
                                            &jid,
                                            &[],
                                        );
                                    }
                                })
                                .await;
                            });
                        }
                        if let (Some(rec), Some(cb)) = (stopped_rec, bg_cb) {
                            if let Some(rt) = runtime_handle {
                                rt.spawn(async move {
                                    cb(rec);
                                });
                            } else {
                                cb(rec);
                            }
                        }
                        if let Ok(mut office) = app_state.office.lock() {
                            office.loops.stop(&session_id, now_ms());
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.loop.stop"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                ui.push_toast(i18n.tr("chat.loop.stop"), i18n.tr("chat.task.stopped"));
            }
            UiAction::OpenSessionWindow(session_id) => match &bridge.backend {
                BridgeBackend::AttachedHttp { action_tx, .. } => {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/open",
                        body: json!({ "id": session_id }),
                        refresh: RefreshKind::None,
                        launch_toast_label: None,
                    });
                }
                BridgeBackend::InProcess {
                    app_state,
                    harnesses,
                    ..
                } => {
                    let (cwd, agent) = app_state
                        .office
                        .lock()
                        .ok()
                        .and_then(|o| {
                            o.sessions
                                .get(&session_id)
                                .map(|s| (s.cwd.clone(), s.agent.clone()))
                        })
                        .or_else(|| {
                            ui.sessions
                                .iter()
                                .find(|s| s.id == session_id)
                                .map(|s| (s.dir.clone(), s.agent.clone()))
                        })
                        .unwrap_or_default();
                    let toast_tx = bridge.toast_tx.clone();
                    let svc = harnesses.clone();
                    let title = i18n.tr("drawer.openWindowIde");
                    std::thread::spawn(move || {
                        let msg = if !cwd.is_empty() && std::path::Path::new(&cwd).exists() {
                            match station_core::state::stranded::open_folder(std::path::Path::new(
                                &cwd,
                            )) {
                                Ok(()) => cwd,
                                Err(e) => e,
                            }
                        } else if !agent.is_empty() {
                            match svc.open(&agent) {
                                Ok(o) => launch_outcome_toast(&agent, &o).1,
                                Err(e) => e.to_string(),
                            }
                        } else {
                            "no folder".to_owned()
                        };
                        let _ = toast_tx.try_send((title, msg));
                    });
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(i18n.tr("drawer.openWindowIde"), i18n.tr("drawer.unreachable"));
                }
            },
            UiAction::SwitchAccount { session_id, target } => match &bridge.backend {
                BridgeBackend::AttachedHttp { action_tx, .. } => {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/accounts/use",
                        body: json!({ "name": target, "id": session_id }),
                        refresh: RefreshKind::All,
                        launch_toast_label: None,
                    });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    if let Ok(mut accts) = app_state.claude_accounts.lock() {
                        let res = accts.mutate("use", &json!({ "name": target }));
                        ui.accounts = parse_accounts_from_view(&accts.view());
                        let ok = res.get("ok").and_then(Value::as_bool).unwrap_or(false);
                        let msg = if ok {
                            i18n.tr_vars(
                                "drawer.acct.moved",
                                &[("to", if target.is_empty() { "Main" } else { &target })],
                            )
                        } else {
                            i18n.tr("drawer.acct.failed")
                        };
                        ui.push_toast(i18n.tr("drawer.acct.label"), msg);
                    }
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(i18n.tr("drawer.acct.label"), i18n.tr("drawer.unreachable"));
                }
            },
            UiAction::SendPrompt { session_id, text } => {
                let clean: String = station_core::redact::redact(text.trim())
                    .chars()
                    .take(4000)
                    .collect();
                if clean.is_empty() {
                    return Ok(());
                }
                let ui_sess = ui.sessions.iter().find(|s| s.id == session_id);
                let fallback_agent = ui_sess
                    .map(|s| s.agent.clone())
                    .unwrap_or_else(|| "claude".to_owned());
                match &bridge.backend {
                    BridgeBackend::AttachedHttp {
                        snapshot,
                        action_tx,
                        ..
                    } => {
                        let is_busy = ui_sess
                            .map(|s| s.status != "rest")
                            .or_else(|| {
                                snapshot.lock().ok().and_then(|snap| {
                                    snap.sessions
                                        .iter()
                                        .find(|s| s.id == session_id)
                                        .map(|s| s.status != "rest")
                                })
                            })
                            .unwrap_or(false);
                        let (path, body) = if is_busy {
                            (
                                "/api/tasks/steer",
                                json!({
                                    "sid": session_id,
                                    "text": clean,
                                }),
                            )
                        } else {
                            (
                                "/api/tasks",
                                json!({
                                    "sid": session_id,
                                    "text": clean,
                                    "agent": fallback_agent,
                                }),
                            )
                        };
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path,
                            body,
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let ts = now_ms();
                        let (cwd, agent, name, is_busy) = {
                            let office = app_state.office.lock().unwrap_or_else(|e| e.into_inner());
                            office
                                .sessions
                                .get(&session_id)
                                .map(|s| {
                                    (
                                        s.cwd.clone(),
                                        s.agent.clone(),
                                        s.name.clone(),
                                        s.status != "rest",
                                    )
                                })
                                .unwrap_or_else(|| {
                                    (
                                        String::new(),
                                        fallback_agent.clone(),
                                        session_id.clone(),
                                        true,
                                    )
                                })
                        };
                        if !is_busy
                            && !cwd.is_empty()
                            && let Some(rt) = runtime_handle
                        {
                            // Idle session with a live runtime: dispatch immediately via TaskManager
                            // (never double-enqueue into steer_queue).
                            let tasks = app_state.tasks.clone();
                            let toast_tx = bridge.toast_tx.clone();
                            let req = station_core::state::tasks::TaskStartRequest {
                                dir: cwd,
                                text: clean,
                                agent: agent.clone(),
                                model: String::new(),
                                fork: false,
                            };
                            rt.spawn(async move {
                                let res = station_core::state::tasks::start_and_spawn(
                                    tasks, req, ts, None,
                                );
                                if res.get("ok").and_then(Value::as_bool) != Some(true) {
                                    let code = res
                                        .get("code")
                                        .and_then(Value::as_str)
                                        .unwrap_or("queued");
                                    let _ = toast_tx
                                        .try_send(("Prompt".to_owned(), format!("{agent}: {code}")));
                                }
                            });
                        } else if let Ok(mut q) = app_state.steer_queue.lock() {
                            q.enqueue(
                                station_core::state::steer::QueuedSteer {
                                    key: session_id.clone(),
                                    sid: Some(session_id.clone()),
                                    dir: (!cwd.is_empty()).then_some(cwd.clone()),
                                    agent: agent.clone(),
                                    text: clean.clone(),
                                    name,
                                    at: ts,
                                },
                                ts,
                            );
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("drawer.compose.send"), i18n.tr("drawer.unreachable"));
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Pop);
                }
            }
            UiAction::StartTaskSheet {
                agent,
                model,
                dir,
                text,
                photos,
            } => {
                let clean: String = station_core::redact::redact(text.trim())
                    .chars()
                    .take(4000)
                    .collect();
                if clean.is_empty() {
                    return Ok(());
                }
                let norm_agent = match agent.trim().to_ascii_lowercase().as_str() {
                    "codex" => "codex",
                    "antigravity" | "gemini" => "antigravity",
                    "opencode" => "opencode",
                    _ => "claude",
                }
                .to_owned();
                let target_dir = if dir.trim().is_empty() {
                    ui.sessions
                        .first()
                        .map(|s| s.dir.clone())
                        .unwrap_or_default()
                } else {
                    dir.trim().to_owned()
                };
                let photo_list: Vec<String> = photos.into_iter().take(4).collect();
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/tasks",
                            body: json!({
                                "agent": norm_agent,
                                "model": model,
                                "dir": target_dir,
                                "text": clean,
                                "images": photo_list,
                            }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        if station_core::state::models::is_unc_or_network_path(&target_dir) {
                            ui.push_toast(i18n.tr("chat.task.title"), i18n.tr("chat.task.noDir"));
                            return Ok(());
                        }
                        let ts = now_ms();
                        if !target_dir.is_empty()
                            && let Some(rt) = runtime_handle
                        {
                            let app_state_spawn = Arc::clone(app_state);
                            let claude_config_dir = if norm_agent == "claude" {
                                app_state
                                    .claude_accounts
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .active_dir()
                            } else {
                                None
                            };
                            let use_bg = app_state
                                .prefs
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .get("phoneTasksBg")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let req = station_core::state::tasks::WorkRequest {
                                dir: target_dir.clone(),
                                text: clean,
                                agent: norm_agent.clone(),
                                model,
                                fork: false,
                                resume_sid: None,
                                claude_config_dir,
                                images: photo_list,
                                use_bg,
                                data_dir: Some(app_state.data_dir.clone()),
                                port: Some(
                                    app_state
                                        .bound_port
                                        .load(std::sync::atomic::Ordering::Relaxed),
                                ),
                                thread_key: Some(format!("dir:{target_dir}")),
                                task_id: None,
                                station_exe: std::env::current_exe().ok(),
                            };
                            rt.spawn(async move {
                                let _ = station_core::http::api::spawn_work_with_card(
                                    &app_state_spawn,
                                    req,
                                );
                            });
                        } else if let Ok(mut q) = app_state.steer_queue.lock() {
                            q.enqueue(
                                station_core::state::steer::QueuedSteer {
                                    key: format!("task-{}", ts),
                                    sid: None,
                                    dir: (!target_dir.is_empty()).then_some(target_dir),
                                    agent: norm_agent.clone(),
                                    text: clean,
                                    name: norm_agent.clone(),
                                    at: ts,
                                },
                                ts,
                            );
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Pop);
                }
            }
            UiAction::SendGroupChat {
                text,
                reply_to,
                sticker,
            } => {
                let clean = station_core::redact::redact(text.trim());
                if clean.is_empty() && sticker.is_none() {
                    return Ok(());
                }
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({
                                "op": "send",
                                "text": clean,
                                "replyTo": reply_to,
                                "sticker": sticker,
                            }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            let ts = now_ms();
                            let reply_ref = reply_to
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .and_then(|rid| office.chat.reply_ref(rid));
                            let msg = office.chat.send_rich(
                                "me",
                                "Boss",
                                &clean,
                                ts,
                                false,
                                sticker,
                                None,
                                reply_ref,
                            );
                            let _ = office.save_chat();
                            office.broadcast(json!({ "k": "chat", "op": "send", "m": msg }));
                            sync_office_chat_to_ui(&office, ui);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Chat);
                }
            }
            UiAction::ReactGroupChat { id, emoji } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "react", "id": id, "emoji": emoji }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            if office.chat.react(&id, "me", &emoji) {
                                let _ = office.save_chat();
                                let m = office.chat.by_id(&id).cloned();
                                office.broadcast(
                                    json!({ "k": "chat", "op": "react", "id": id, "m": m }),
                                );
                                sync_office_chat_to_ui(&office, ui);
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Pop);
                }
            }
            UiAction::RecallGroupChat { id } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "recall", "id": id }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            if office.chat.recall(&id) {
                                let _ = office.save_chat();
                                office.broadcast(
                                    json!({ "k": "chat", "op": "recall", "id": id }),
                                );
                                sync_office_chat_to_ui(&office, ui);
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::PinGroupChat { id } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "pin", "id": id }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            if office.chat.pin(&id) {
                                let _ = office.save_chat();
                                office.broadcast(json!({ "k": "chat", "op": "pin", "id": id }));
                                sync_office_chat_to_ui(&office, ui);
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::CreateGroupPoll { q, opts } => {
                let q_clean = station_core::redact::redact(q.trim());
                let opts_clean: Vec<String> = opts
                    .iter()
                    .take(6)
                    .map(|o| station_core::redact::redact(o.trim()))
                    .filter(|o| !o.is_empty())
                    .collect();
                if q_clean.is_empty() || opts_clean.len() < 2 {
                    return Ok(());
                }
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "poll", "q": q_clean, "opts": opts_clean }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            let ts = now_ms();
                            if let Some(msg) =
                                office.chat.poll("me", "Boss", &q_clean, &opts_clean, ts)
                            {
                                let _ = office.save_chat();
                                office.broadcast(json!({ "k": "chat", "op": "poll", "m": msg }));
                                sync_office_chat_to_ui(&office, ui);
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Pop);
                }
            }
            UiAction::VoteGroupPoll { id, option_index } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "vote", "id": id, "i": option_index }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            if office.chat.vote(&id, "me", option_index) {
                                let _ = office.save_chat();
                                let m = office.chat.by_id(&id).cloned();
                                office.broadcast(
                                    json!({ "k": "chat", "op": "vote", "id": id, "m": m }),
                                );
                                sync_office_chat_to_ui(&office, ui);
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::RsvpGroupRemind { id, yes } => {
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "rsvp", "id": id, "yes": yes }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            if office.chat.rsvp(&id, "me", yes) {
                                let _ = office.save_chat();
                                let m = office.chat.by_id(&id).cloned();
                                office.broadcast(
                                    json!({ "k": "chat", "op": "rsvp", "id": id, "m": m }),
                                );
                                sync_office_chat_to_ui(&office, ui);
                            }
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::SendGroupPhoto => {
                let Some(data_url) = render_group_chat_photo_data_url(
                    &ui,
                    &i18n,
                    world_params.shared_fonts.as_deref_mut(),
                    &bridge.assets_dir,
                ) else {
                    return Ok(());
                };
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/chat",
                            body: json!({ "op": "photo", "data": data_url }),
                            refresh: RefreshKind::Chat,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            let ts = now_ms();
                            let msg = office.chat.photo("me", "Boss", data_url, ts);
                            let _ = office.save_chat();
                            office.broadcast(json!({ "k": "chat", "op": "photo", "m": msg }));
                            sync_office_chat_to_ui(&office, ui);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("chat.group"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Shutter);
                }
            }
            UiAction::FetchChatImage { id } => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::FetchImage { id });
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    let resolved = app_state
                        .images
                        .lock()
                        .ok()
                        .and_then(|st| st.lookup(&id).ok());
                    if let Some((path, _mime)) = resolved {
                        let async_tx = bridge.async_tx.clone();
                        let img_id = id.clone();
                        let gone_msg = i18n.tr("activity.image.gone");
                        std::thread::spawn(move || {
                            let res = station_core::store::images::read_image_bytes_bounded(
                                &path,
                                MAX_CHAT_IMAGE_BYTES as u64,
                            )
                            .map_err(|_| gone_msg)
                            .and_then(|bytes| decode_bounded_chat_preview(img_id, &bytes));
                            let _ = async_tx.try_send(BridgeAsyncResult::ChatImage(res));
                        });
                    } else {
                        ui.push_toast(i18n.tr("chat.photo"), i18n.tr("activity.image.gone"));
                    }
                }
                BridgeBackend::BindError { .. } => {
                    ui.push_toast(i18n.tr("chat.photo"), i18n.tr("drawer.unreachable"));
                    return Ok(());
                }
            },
            UiAction::PreviewChatDataUrl { id, data_url } => {
                let async_tx = bridge.async_tx.clone();
                let gone_msg = i18n.tr("activity.image.gone");
                std::thread::spawn(move || {
                    let res = decode_chat_data_url(id, &data_url).map_err(|_| gone_msg);
                    let _ = async_tx.try_send(BridgeAsyncResult::ChatImage(res));
                });
            }
            UiAction::SyncWhiteboardTodos(mut todos) => {
                for t in &mut todos {
                    t.text = station_core::redact::redact(t.text.trim())
                        .chars()
                        .take(140)
                        .collect();
                }
                ui.session_todos = todos.clone();
                let text = station_ui::drawers::whiteboard::format_todos_markdown(&todos);
                ui.whiteboard_text = text.clone();
                let todos_json = todos_to_json_values(&todos);
                match &bridge.backend {
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut office) = app_state.office.lock() {
                            let _ = office.set_todos(todos_json);
                        }
                    }
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/todos",
                            body: json!({ "todos": todos_json }),
                            refresh: RefreshKind::Live,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(i18n.tr("board.cardTitle"), i18n.tr("board.saveOffline"));
                        return Ok(());
                    }
                }
                if let (Some(mats), Some(imgs), Some(shared_fonts)) = (
                    world_params.materials.as_deref_mut(),
                    world_params.images.as_deref_mut(),
                    world_params.shared_fonts.as_deref_mut(),
                ) {
                    let fonts = shared_fonts.get_or_init();
                    for wb_mat in &aux.wb_q {
                        station_3d::furniture::redraw_whiteboard_surface(
                            &text,
                            ui.streamer_mode,
                            &wb_mat.0,
                            mats,
                            imgs,
                            fonts,
                        );
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Pop);
                }
            }
            UiAction::SaveQuickCmds(cmds) => {
                let sanitized: Vec<station_ui::state::QuickCmd> = cmds
                    .into_iter()
                    .take(12)
                    .filter_map(|c| {
                        let label: String = station_core::redact::redact(c.label.trim())
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(24)
                            .collect();
                        let text: String = station_core::redact::redact(c.text.trim())
                            .chars()
                            .take(2000)
                            .collect();
                        (!label.is_empty() && !text.is_empty())
                            .then_some(station_ui::state::QuickCmd { label, text })
                    })
                    .collect();
                let list_json: Vec<Value> = sanitized
                    .iter()
                    .map(|c| json!({ "label": c.label, "prompt": c.text }))
                    .collect();
                ui.chat_quick_cmds = sanitized;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/quick",
                            body: json!({ "list": list_json }),
                            refresh: RefreshKind::None,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { .. } | BridgeBackend::BindError { .. } => {
                        let _ = station_core::atomic::write_json_atomic(
                            &bridge.data_dir.join("quick.json"),
                            &list_json,
                        );
                    }
                }
            }
        other => return Err(other),
    }
    Ok(())
}
