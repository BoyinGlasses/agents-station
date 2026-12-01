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
            UiAction::LaunchHarness(id) => {
                let label = ui
                    .harnesses
                    .iter()
                    .find(|h| h.id == id)
                    .map(|h| h.label.clone())
                    .or_else(|| {
                        if let BridgeBackend::AttachedHttp { snapshot, .. } = &bridge.backend {
                            snapshot.lock().ok().and_then(|s| {
                                s.harnesses
                                    .iter()
                                    .find(|h| h.id == id)
                                    .map(|h| h.label.clone())
                            })
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| id.clone());
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/harnesses/launch",
                            body: json!({ "id": id }),
                            refresh: RefreshKind::Harnesses,
                            launch_toast_label: Some(label),
                        });
                    }
                    BridgeBackend::InProcess {
                        harnesses,
                        harness_poller,
                        ..
                    }
                    | BridgeBackend::BindError {
                        harnesses,
                        harness_poller,
                        ..
                    } => {
                        let svc = harnesses.clone();
                        let toast_tx = bridge.toast_tx.clone();
                        let wakeup = harness_poller.wakeup_handle();
                        std::thread::spawn(move || {
                            let notice = match svc.open(&id) {
                                Ok(outcome) => launch_outcome_toast(&label, &outcome),
                                Err(err) => launch_error_toast(&label, &err.to_string()),
                            };
                            let _ = toast_tx.try_send(notice);
                            wakeup.trigger();
                        });
                    }
                }
            }
            UiAction::AddCustomHarness {
                id,
                label,
                path,
                hook_agent,
            } => {
                let payload = json!({
                    "op": "upsert",
                    "id": id,
                    "label": label,
                    "path": path,
                    "hook_agent": hook_agent,
                });
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/harnesses/custom",
                            body: payload,
                            refresh: RefreshKind::Harnesses,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        harnesses,
                        harness_poller,
                        ..
                    }
                    | BridgeBackend::BindError {
                        harnesses,
                        harness_poller,
                        ..
                    } => {
                        let _ = harnesses.mutate_custom(payload);
                        harness_poller.trigger_refresh();
                    }
                }
            }
            UiAction::RemoveCustomHarness(id) => {
                let payload = json!({
                    "op": "remove",
                    "id": id,
                });
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/harnesses/custom",
                            body: payload,
                            refresh: RefreshKind::Harnesses,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess {
                        harnesses,
                        harness_poller,
                        ..
                    }
                    | BridgeBackend::BindError {
                        harnesses,
                        harness_poller,
                        ..
                    } => {
                        let _ = harnesses.mutate_custom(payload);
                        harness_poller.trigger_refresh();
                    }
                }
            }
            UiAction::FetchWrapped => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::FetchWrapped);
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    let replay_dir = app_state.data_dir.join("replay");
                    let async_tx = bridge.async_tx.clone();
                    std::thread::spawn(move || {
                        let val =
                            station_core::store::wrapped::week_summary(&replay_dir, 7, now_ms());
                        let _ = async_tx.try_send(BridgeAsyncResult::WrappedSummary(Ok(
                            parse_wrapped_from_json(&val),
                        )));
                    });
                }
                BridgeBackend::BindError { .. } => {
                    ui.wrapped.loading = false;
                    ui.wrapped.loaded = true;
                    ui.wrapped.error = Some(i18n.tr("wrapped.loadFailed"));
                    ui.push_toast(i18n.tr("ui.wrapped.title"), i18n.tr("wrapped.loadFailed"));
                    return Ok(());
                }
            },
            UiAction::ExportWrappedPng { copy_clipboard } => {
                let shots_dir = bridge.data_dir.join("shots");
                let input = build_wrapped_card_input(
                    &ui,
                    &i18n,
                    Some(&shots_dir),
                    Some(&bridge.assets_dir),
                );
                let assets_dir = bridge.assets_dir.clone();
                let date_tag = sanitize_wrapped_date_tag(&ui.wrapped.to);
                let toast_title = i18n.tr("ui.wrapped.title");
                let copied_msg = i18n.tr("wrapped.copied");
                let copy_failed_msg = i18n.tr_vars(
                    "wrapped.copyFailed",
                    &[("button", &i18n.tr("ui.wrapped.save"))],
                );
                let photo_failed_msg = i18n.tr("ui.photo.failed");
                let async_tx = bridge.async_tx.clone();

                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Shutter);
                }
                std::thread::spawn(move || {
                    let mut fonts = station_canvas2d::FontEngine::from_assets_dir(&assets_dir);
                    let surf = station_canvas2d::draw_wrapped_card(&input, &mut fonts);
                    let png_res = station_canvas2d::encode_rgba_to_png(&surf);
                    let result = match png_res {
                        Ok(png_bytes) => {
                            let _ = std::fs::create_dir_all(&shots_dir);
                            let fname = format!("wrapped-{date_tag}-{}.png", now_ms());
                            let out_path = shots_dir.join(&fname);
                            if std::fs::write(&out_path, &png_bytes).is_ok() {
                                let rel = format!("shots/{fname}");
                                let toast_body = if copy_clipboard {
                                    if copy_rgba_or_path_to_clipboard(
                                        &surf,
                                        &out_path.to_string_lossy(),
                                    ) {
                                        copied_msg
                                    } else {
                                        copy_failed_msg
                                    }
                                } else {
                                    rel.clone()
                                };
                                BridgeAsyncResult::WrappedExported {
                                    rel_path: Some(rel),
                                    toast_title,
                                    toast_body,
                                }
                            } else {
                                BridgeAsyncResult::WrappedExported {
                                    rel_path: None,
                                    toast_title,
                                    toast_body: photo_failed_msg,
                                }
                            }
                        }
                        Err(_) => BridgeAsyncResult::WrappedExported {
                            rel_path: None,
                            toast_title,
                            toast_body: photo_failed_msg,
                        },
                    };
                    drop(surf);
                    let _ = async_tx.try_send(result);
                });
            }
            UiAction::FetchBurn(range) => {
                ui.burn_drawer.range = range;
                ui.burn_drawer.loading = true;
                ui.burn_drawer.error = None;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchBurn(range));
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let (summary, info) = {
                                let otel = state.otel.lock().unwrap_or_else(|e| e.into_inner());
                                (otel.burn_summary(range.api_str(), now_ms()), otel.info())
                            };
                            let mut val = json!(summary);
                            if let Some(obj) = val.as_object_mut() {
                                obj.insert("ok".to_owned(), Value::Bool(true));
                                obj.insert("range".to_owned(), Value::String(range.api_str().to_owned()));
                                obj.insert("days".to_owned(), info.get("days").cloned().unwrap_or(json!(0)));
                                let settings_path = state.claude_dir.join("settings.json");
                                let setup = std::fs::read_to_string(&settings_path)
                                    .ok()
                                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                                    .and_then(|v| v.get("env").and_then(Value::as_object).cloned())
                                    .map(|env| {
                                        if !station_core::store::otel_setup::marked_keys(&env).is_empty() {
                                            "ours"
                                        } else if env.get("CLAUDE_CODE_ENABLE_TELEMETRY").and_then(Value::as_str) == Some("1") {
                                            "other"
                                        } else {
                                            "none"
                                        }
                                    })
                                    .unwrap_or("none");
                                obj.insert("setup".to_owned(), Value::String(setup.to_owned()));
                            }
                            let _ = async_tx.try_send(BridgeAsyncResult::BurnData(Ok(
                                parse_burn_drawer_from_json(range, &val),
                            )));
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.burn_drawer.loading = false;
                        ui.burn_drawer.loaded_range = Some(range);
                        ui.burn_drawer.error = Some(i18n.tr("burn.unreachable"));
                        ui.push_toast(i18n.tr("burn.title"), i18n.tr("burn.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::FetchVaultList { query, fresh, seq } => {
                if seq > ui.vault_drawer.req_seq {
                    ui.vault_drawer.req_seq = seq;
                }
                ui.vault_drawer.loading = true;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchVaultList { query, fresh, seq });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let mut vault = state.vault.lock().unwrap_or_else(|e| e.into_inner());
                            if fresh || vault.scanned_at() == 0 {
                                let _ = vault.scan_claude_projects(&state.claude_dir);
                            }
                            let stats = vault.stats();
                            let items: Vec<Value> = vault
                                .search(&query, 60)
                                .into_iter()
                                .map(|e| json!(e))
                                .collect();
                            let val = json!({ "stats": stats, "items": items });
                            let (parsed_items, total_count, total_bytes) = parse_vault_list_from_json(&val);
                            let _ = async_tx.try_send(BridgeAsyncResult::VaultList {
                                seq,
                                items: parsed_items,
                                total_count,
                                total_bytes,
                            });
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.vault_drawer.loading = false;
                        ui.vault_drawer.loaded = true;
                        ui.push_toast(i18n.tr("vault.title"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::FetchVaultTranscript(sid) => {
                if !station_core::store::vault::is_valid_sid(&sid) {
                    ui.vault_drawer.transcript_loading = None;
                    ui.push_toast(i18n.tr("vault.title"), i18n.tr("vault.gotIt"));
                    return Ok(());
                }
                ui.vault_drawer.transcript_loading = Some(sid.clone());
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchVaultTranscript { sid });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let mut vault = state.vault.lock().unwrap_or_else(|e| e.into_inner());
                            if vault.scanned_at() == 0 {
                                let _ = vault.scan_claude_projects(&state.claude_dir);
                            }
                            let rec = vault
                                .get_transcript(&sid)
                                .and_then(|r| parse_vault_transcript_from_json(&json!({ "rec": r })));
                            let _ = async_tx.try_send(BridgeAsyncResult::VaultTranscript(rec));
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.vault_drawer.transcript_loading = None;
                        ui.push_toast(i18n.tr("vault.title"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::FetchVaultReport => {
                ui.vault_drawer.report.loading = true;
                ui.vault_drawer.report.error = None;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchVaultReport);
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let mut vault = state.vault.lock().unwrap_or_else(|e| e.into_inner());
                            if vault.scanned_at() == 0 {
                                let _ = vault.scan_claude_projects(&state.claude_dir);
                            }
                            let since = now_ms().saturating_sub(7 * 86_400_000);
                            let prompts = vault.recent_prompts(since);
                            drop(vault);
                            let rep_val = json!(station_core::store::prompt_report::build_prompt_report(
                                &prompts, 3
                            ));
                            let _ = async_tx.try_send(BridgeAsyncResult::VaultReport(Ok(
                                parse_vault_report_from_json(&rep_val),
                            )));
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.vault_drawer.report.loading = false;
                        ui.vault_drawer.report.loaded = true;
                        ui.vault_drawer.report.error = Some(i18n.tr("drawer.unreachable"));
                        ui.push_toast(i18n.tr("vault.tabReport"), i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::CopyToClipboard {
                text,
                toast_title,
                toast_body,
            } => {
                let toast_tx = bridge.toast_tx.clone();
                let fail_msg = i18n.tr("drawer.copyFailed");
                std::thread::spawn(move || {
                    let ok = arboard::Clipboard::new()
                        .and_then(|mut cb| cb.set_text(text))
                        .is_ok();
                    let _ = toast_tx.try_send((toast_title, if ok { toast_body } else { fail_msg }));
                });
            }
            UiAction::SysAction {
                action,
                target,
                force,
                start,
            } => {
                let title = i18n.tr("ui.macDrawer.title");
                let ok_msg = i18n.tr("mac.action.done");
                let err_msg = i18n.tr("mac.action.failed");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::SysMutate {
                            path: "/api/sys/action",
                            body: json!({
                                "action": action,
                                "target": target,
                                "force": force,
                                "start": start,
                            }),
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let toast_tx = bridge.toast_tx.clone();
                        bridge.sys_refresh_due = true;
                        std::thread::spawn(move || {
                            let res = state.sys.action(&action, Some(&target), force, start);
                            let ok = res.get("ok").and_then(Value::as_bool).unwrap_or(false);
                            let _ = toast_tx.try_send((title, if ok { ok_msg } else { err_msg }));
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, i18n.tr("mac.action.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::SetSysAutoClose(hours) => {
                ui.mac_drawer.auto_close_hours = hours;
                let title = i18n.tr("mac.auto.label");
                let ok_msg = if hours == 0 {
                    i18n.tr("mac.auto.savedOff")
                } else {
                    i18n.tr_vars("mac.auto.saved", &[("n", &hours.to_string())])
                };
                let err_msg = i18n.tr("mac.action.failed");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::SysMutate {
                            path: "/api/sys/auto",
                            body: json!({ "hours": hours }),
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let ok = app_state
                            .prefs
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .set_auto_close(hours)
                            .unwrap_or(false);
                        ui.push_toast(title, if ok { ok_msg } else { err_msg });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, i18n.tr("mac.action.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::FetchStranded { fresh } => {
                ui.mac_drawer.stranded_loading = true;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchStranded { fresh });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let (dirs, in_use) = collect_in_process_stranded_dirs(&state);
                            let snap = state
                                .stranded
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .scan(&dirs, &in_use, now_ms(), fresh);
                            let val = json!({ "repos": snap.repos, "items": snap.items });
                            let (items, repos) = parse_stranded_from_json(&val);
                            let _ = async_tx.try_send(BridgeAsyncResult::StrandedData { items, repos });
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.mac_drawer.stranded_loading = false;
                        ui.mac_drawer.stranded_loaded = true;
                        ui.push_toast(
                            i18n.tr("mac.stranded.title"),
                            i18n.tr("mac.action.unreachable"),
                        );
                        return Ok(());
                    }
                }
            }
            UiAction::OpenStranded(id) => {
                let title = i18n.tr("mac.stranded.title");
                let ok_msg = i18n.tr("mac.stranded.open");
                let err_msg = i18n.tr("mac.action.failed");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::StrandedMutate {
                            path: "/api/stranded/open",
                            id,
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let entry = app_state
                            .stranded
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .entry(&id);
                        if let Some(entry) = entry {
                            let path = PathBuf::from(&entry.item.path);
                            let toast_tx = bridge.toast_tx.clone();
                            std::thread::spawn(move || {
                                let ok = station_core::state::stranded::open_folder(&path).is_ok();
                                let _ = toast_tx.try_send((title, if ok { ok_msg } else { err_msg }));
                            });
                        } else {
                            ui.push_toast(title, i18n.tr("mac.stranded.gone"));
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, i18n.tr("mac.action.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::RemoveStranded(id) => {
                let title = i18n.tr("mac.stranded.title");
                let ok_msg = i18n.tr("mac.action.done");
                let err_msg = i18n.tr("mac.action.failed");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::StrandedMutate {
                            path: "/api/stranded/remove",
                            id,
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        let toast_tx = bridge.toast_tx.clone();
                        std::thread::spawn(move || {
                            let (dirs, in_use) = collect_in_process_stranded_dirs(&state);
                            let res = state
                                .stranded
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .remove(&id, &in_use);
                            let _ = toast_tx.try_send((
                                title,
                                if res.ok { ok_msg } else { err_msg },
                            ));
                            let snap = state
                                .stranded
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .scan(&dirs, &in_use, now_ms(), true);
                            let (items, repos) =
                                parse_stranded_from_json(&json!({ "repos": snap.repos, "items": snap.items }));
                            let _ = async_tx.try_send(BridgeAsyncResult::StrandedData { items, repos });
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, i18n.tr("mac.action.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::FetchAiAccounts => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::FetchAiAccounts);
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    let state = Arc::clone(app_state);
                    let async_tx = bridge.async_tx.clone();
                    std::thread::spawn(move || {
                        let _ = async_tx.try_send(build_in_process_ai_accounts(&state));
                    });
                }
                BridgeBackend::BindError { .. } => {
                    ui.ai_accounts.loaded = true;
                    ui.push_toast(i18n.tr("ai.title"), i18n.tr("drawer.unreachable"));
                    return Ok(());
                }
            },
            UiAction::AiAccountMutate {
                provider,
                action,
                body,
            } => {
                let clean_body = redact_ai_mutate_body(body);
                let title = i18n.tr("ai.title");
                let ok_msg = i18n.tr("mac.action.done");
                let err_msg = i18n.tr("ai.failed");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::AiAccountMutate {
                            provider,
                            action,
                            body: clean_body,
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let res = match provider {
                                AiProviderTab::Claude => state
                                    .claude_accounts
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .mutate(&action, &clean_body),
                                AiProviderTab::Codex => state
                                    .codex_accounts
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .mutate(&action, &clean_body),
                                AiProviderTab::Antigravity => state
                                    .ag_accounts
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .mutate(&action, &clean_body),
                            };
                            let ok = res.get("ok").and_then(Value::as_bool).unwrap_or(false);
                            let code = res
                                .get("code")
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            let _ = async_tx.try_send(BridgeAsyncResult::AiAccountNotice {
                                title,
                                ok,
                                code,
                                ok_msg,
                                err_msg,
                            });
                            let _ = async_tx.try_send(build_in_process_ai_accounts(&state));
                        });
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::FetchPhoneStatus => match &bridge.backend {
                BridgeBackend::AttachedHttp { query_tx, .. } => {
                    let _ = query_tx.try_send(RemoteQueryCmd::FetchPhoneStatus);
                }
                BridgeBackend::InProcess { app_state, .. } => {
                    let state = Arc::clone(app_state);
                    let async_tx = bridge.async_tx.clone();
                    std::thread::spawn(move || {
                        let _ = async_tx.try_send(build_in_process_phone_status(&state));
                    });
                }
                BridgeBackend::BindError { .. } => {
                    ui.phone_modal.loaded = true;
                    ui.push_toast(i18n.tr("ui.phoneModal.title"), i18n.tr("drawer.unreachable"));
                    return Ok(());
                }
            },
            UiAction::ToggleLan(on) => {
                let title = i18n.tr("ui.phoneModal.title");
                let on_msg = i18n.tr("topbar.phone.isOn");
                let off_msg = i18n.tr("topbar.phone.isOff");
                let err_msg = i18n.tr("drawer.unreachable");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::PhoneMutate {
                            path: "/api/lan",
                            body: json!({ "on": on }),
                            toast_title: title,
                            toast_ok: if on { on_msg } else { off_msg },
                            toast_empty: None,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let lan_fixed =
                            app_state.lan_fixed.load(std::sync::atomic::Ordering::Relaxed);
                        if !lan_fixed {
                            let mut prefs = app_state.prefs.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = prefs.set("lan", if on { Some(Value::Bool(true)) } else { None });
                        }
                        ui.phone_modal.lan_on = if lan_fixed { true } else { on };
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        let toast_tx = bridge.toast_tx.clone();
                        if let Some(rt) = runtime_handle.clone() {
                            rt.spawn(async move {
                                let _ = state.sync_lan(on).await;
                                let actual_msg = if state.lan_is_on() { on_msg } else { off_msg };
                                let _ = async_tx.try_send(build_in_process_phone_status(&state));
                                let _ = toast_tx.try_send((title, actual_msg));
                            });
                        } else {
                            let actual_msg = if state.lan_is_on() { on_msg } else { off_msg };
                            ui.push_toast(title, actual_msg);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, err_msg);
                        return Ok(());
                    }
                }
            }
            UiAction::ToggleTunnel(on) => {
                let title = i18n.tr("topbar.phone.tabAway");
                let ok_msg = i18n.tr(if on {
                    "topbar.phone.tunStarting"
                } else {
                    "topbar.phone.isOff"
                });
                let err_msg = i18n.tr("drawer.unreachable");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::PhoneMutate {
                            path: "/api/tunnel",
                            body: json!({ "on": on }),
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_empty: None,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        {
                            let mut prefs = app_state.prefs.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = prefs.set("tunnel", if on { Some(Value::Bool(true)) } else { None });
                        }
                        ui.phone_modal.tunnel_on = on;
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        let toast_tx = bridge.toast_tx.clone();
                        if on {
                            if let Some(rt) = runtime_handle.clone() {
                                rt.spawn(async move {
                                    let _ = state.tunnel.start(Arc::clone(&state)).await;
                                    let _ = async_tx.try_send(build_in_process_phone_status(&state));
                                    let _ = toast_tx.try_send((title, ok_msg));
                                });
                            } else {
                                ui.push_toast(title, err_msg);
                            }
                        } else {
                            std::thread::spawn(move || {
                                let _ = state.tunnel.stop();
                                let _ = async_tx.try_send(build_in_process_phone_status(&state));
                                let _ = toast_tx.try_send((title, ok_msg));
                            });
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, err_msg);
                        return Ok(());
                    }
                }
            }
            UiAction::SetTunnelDomain(host) => {
                let clean = station_core::redact::redact(&host).trim().to_ascii_lowercase();
                let title = i18n.tr("topbar.phone.fixedTitle");
                let err_msg = i18n.tr("mac.action.failed");
                if !clean.is_empty() && !is_valid_tunnel_host_input(&clean) {
                    ui.push_toast(title, err_msg);
                    return Ok(());
                }
                let ok_msg = i18n.tr("mac.action.done");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::PhoneMutate {
                            path: "/api/tunnel/domain",
                            body: json!({ "host": clean }),
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_empty: None,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        {
                            let mut prefs = app_state.prefs.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = prefs.set(
                                "tunnelDomain",
                                if clean.is_empty() {
                                    None
                                } else {
                                    Some(Value::String(clean.clone()))
                                },
                            );
                        }
                        ui.phone_modal.tunnel_domain = clean.clone();
                        ui.phone_modal.tunnel_domain_draft = clean;
                        let state = Arc::clone(app_state);
                        let async_tx = bridge.async_tx.clone();
                        std::thread::spawn(move || {
                            let _ = async_tx.try_send(build_in_process_phone_status(&state));
                        });
                        ui.push_toast(title, ok_msg);
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, i18n.tr("drawer.unreachable"));
                        return Ok(());
                    }
                }
            }
            UiAction::TogglePhoneApprove(approve) => {
                let title = i18n.tr("topbar.phone.approve");
                let ok_msg = i18n.tr(if approve {
                    "topbar.phone.isOn"
                } else {
                    "topbar.phone.isOff"
                });
                let err_msg = i18n.tr("drawer.unreachable");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::PhoneMutate {
                            path: "/api/phone",
                            body: json!({ "approve": approve }),
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_empty: None,
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        let tasks_on = {
                            let mut prefs = app_state.prefs.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = prefs.set(
                                "phoneApprove",
                                if approve { Some(Value::Bool(true)) } else { None },
                            );
                            prefs
                                .get("phoneTasks")
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        };
                        app_state
                            .office
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .broadcast(json!({ "k": "phone", "approve": approve, "tasks": tasks_on }));
                        ui.phone_modal.phone_approve = approve;
                        ui.push_toast(title, ok_msg);
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, err_msg);
                        return Ok(());
                    }
                }
            }
            UiAction::UpdatePin { pin } => {
                let title = i18n.tr("topbar.phone.pinTitle");
                let ok_msg = i18n.tr("topbar.phone.pinSaved");
                let weak_msg = i18n.tr("station.pinWeak");
                let err_msg = i18n.tr("drawer.unreachable");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let body = match pin {
                            Some(p) => json!({ "pin": p.trim() }),
                            None => json!({}),
                        };
                        let _ = query_tx.try_send(RemoteQueryCmd::PhoneMutate {
                            path: "/api/pin",
                            body,
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_empty: None,
                            toast_err: weak_msg,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => match pin {
                        None => match app_state.auth.regenerate_pin() {
                            Ok(new_pin) => {
                                ui.pairing_pin = new_pin;
                                ui.push_toast(title, ok_msg);
                            }
                            Err(_) => ui.push_toast(title, err_msg),
                        },
                        Some(raw) => {
                            let trimmed = raw.trim();
                            if station_core::auth::pin_weak(trimmed) {
                                ui.push_toast(title, weak_msg);
                            } else if app_state.auth.set_pin(trimmed).unwrap_or(false) {
                                ui.pairing_pin = app_state.auth.current_pin();
                                ui.push_toast(title, ok_msg);
                            } else {
                                ui.push_toast(title, err_msg);
                            }
                        }
                    },
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, err_msg);
                        return Ok(());
                    }
                }
            }
            UiAction::TestWebPush => {
                let title = i18n.tr("server.push.testTitle");
                let body_txt = i18n.tr("server.push.testBody");
                let ok_msg = i18n.tr("topbar.phone.notifySent");
                let empty_msg = i18n.tr("topbar.phone.pushNone");
                let err_msg = i18n.tr("drawer.unreachable");
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::PhoneMutate {
                            path: "/api/push/test",
                            body: json!({ "title": title, "body": body_txt }),
                            toast_title: title,
                            toast_ok: ok_msg,
                            toast_empty: Some(empty_msg),
                            toast_err: err_msg,
                        });
                    }
                    BridgeBackend::InProcess {
                        app_state,
                        runtime_handle,
                        ..
                    } => {
                        let msg = station_core::store::push::PushMessage {
                            title: title.clone(),
                            body: body_txt,
                            tag: Some("station-test".to_owned()),
                            url: "/phone".to_owned(),
                            urgent: false,
                        };
                        let deliveries = app_state
                            .push
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .prepare_deliveries(&msg, now_ms() / 1000);
                        if deliveries.is_empty() {
                            ui.push_toast(title, empty_msg);
                        } else if let Some(rt) = runtime_handle.clone() {
                            let state = Arc::clone(app_state);
                            let toast_tx = bridge.toast_tx.clone();
                            rt.spawn(async move {
                                let dead = station_core::store::push::deliver_prepared(deliveries).await;
                                if !dead.is_empty()
                                    && let Ok(mut push) = state.push.lock()
                                {
                                    for ep in dead {
                                        push.remove(&ep);
                                    }
                                }
                                let _ = toast_tx.try_send((title, ok_msg));
                            });
                        } else {
                            ui.push_toast(title, ok_msg);
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        ui.push_toast(title, err_msg);
                        return Ok(());
                    }
                }
            }
            UiAction::RefreshTelemetry => {
                bridge.sys_refresh_due = true;
                let sync_dur = bridge.sync_timer.duration();
                bridge.sync_timer.set_elapsed(sync_dur);
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "",
                            body: Value::Null,
                            refresh: RefreshKind::All,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { harness_poller, .. }
                    | BridgeBackend::BindError { harness_poller, .. } => {
                        harness_poller.trigger_refresh();
                    }
                }
            }
        other => return Err(other),
    }
    Ok(())
}
