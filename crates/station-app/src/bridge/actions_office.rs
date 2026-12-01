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
            UiAction::SetViewMode(mode @ (ViewMode::Lite2D | ViewMode::PanelCompact)) => {
                ui.view_mode = mode;
                ui.first_person = false;
                ui.fp_near_label = None;
                ui.fp_billiards = None;
                ui.fp_fade_alpha = 0.0;
                ui.portraits = Default::default();
                *pending_op = PendingWorldOp::UnloadToLite;
                for mut win in &mut tray_params.windows {
                    if mode == ViewMode::PanelCompact {
                        win.resolution.set(420.0, 640.0);
                    } else if win.width() < 600.0 {
                        win.resolution.set(1280.0, 720.0);
                    }
                }
            }
            UiAction::SetViewMode(ViewMode::Mode3D) => {
                ui.view_mode = ViewMode::Mode3D;
                for mut win in &mut tray_params.windows {
                    if win.width() < 600.0 {
                        win.resolution.set(1280.0, 720.0);
                    }
                }
                *pending_op = match *pending_op {
                    PendingWorldOp::Rebuild3d => PendingWorldOp::Rebuild3d,
                    PendingWorldOp::SwapBackdrop(bk) if has_world => {
                        PendingWorldOp::SwapBackdrop(bk)
                    }
                    _ => PendingWorldOp::EnsureMode3d,
                };
            }
            UiAction::SwitchLayout(lay) => {
                ui.layout = lay;
                ui.view_mode = ViewMode::Mode3D;
                *pending_op = PendingWorldOp::Rebuild3d;
                let lay_str = match lay {
                    station_3d::OfficeLayout::Cozy => "cozy",
                    station_3d::OfficeLayout::Pro => "pro",
                    station_3d::OfficeLayout::Hq => "hq",
                };
                persist_pref(&bridge, "layout", json!(lay_str));
            }
            UiAction::SetChibiLook(look) => {
                ui.chibi_look = look;
                ui.portraits.headshots.clear();
                if let Some(ps) = world_params.portrait_studio.as_deref_mut()
                    && let Some(imgs) = world_params.images.as_deref_mut()
                {
                    let removed = ps.invalidate_headshots(imgs);
                    if let Some(ut) = world_params.user_textures.as_deref_mut() {
                        for h in &removed {
                            ut.remove_image(h);
                        }
                    }
                }
                if ui.view_mode == ViewMode::Mode3D {
                    *pending_op = PendingWorldOp::Rebuild3d;
                }
                let look_str = match look {
                    station_3d::ChibiLook::Toy => "toy",
                    station_3d::ChibiLook::Pixar => "pixar",
                };
                persist_pref(&bridge, "chibiLook", json!(look_str));
            }
            UiAction::SwitchBackdrop(bk) => {
                ui.backdrop = bk;
                let bk_str = match bk {
                    station_3d::BackdropKind::City => "city",
                    station_3d::BackdropKind::Countryside => "countryside",
                    station_3d::BackdropKind::Beach => "beach",
                };
                persist_pref(&bridge, "backdrop", json!(bk_str));
                *pending_op = match *pending_op {
                    PendingWorldOp::UnloadToLite => PendingWorldOp::UnloadToLite,
                    PendingWorldOp::UnloadForTray => PendingWorldOp::UnloadForTray,
                    PendingWorldOp::Rebuild3d => PendingWorldOp::Rebuild3d,
                    PendingWorldOp::EnsureMode3d if !has_world => PendingWorldOp::EnsureMode3d,
                    _ if ui.view_mode == ViewMode::Mode3D && has_world => {
                        PendingWorldOp::SwapBackdrop(bk)
                    }
                    other => other,
                };
            }
            UiAction::ToggleNight(night) => {
                ui.night = night;
                ui.time_mode_override = Some(night);
                if let Some(l) = world_params.lighting.as_mut() {
                    l.night = night;
                    l.photo_hour = None;
                    l.room_lights_off = false;
                }
                persist_pref(&bridge, "timeMode", json!(if night { "night" } else { "day" }));
                persist_pref(&bridge, "night", json!(night));
            }
            UiAction::SetLang(code) => {
                i18n.set_lang(&code);
                persist_pref(&bridge, "lang", json!(code));
            }
            UiAction::MinimizeToTray => {
                let is_worker = tray_params.worker_mode.as_ref().is_some_and(|m| m.0);
                bridge.notify_presence_unfocused();
                let _ = notify_parent_in_tray(false);
                if is_worker {
                    // Exit only the heavy Bevy `--gui-worker` so resident RAM drops to the
                    // lightweight parent TrayDaemon + :4310 process (<= 45 MB).
                    tray_params.app_exit.write(AppExit::Success);
                } else {
                    *pending_op = PendingWorldOp::UnloadForTray;
                    for mut win in &mut tray_params.windows {
                        win.visible = false;
                    }
                    if let Some(f) = tray_params.fps.as_mut() {
                        f.hidden_to_tray = true;
                    }
                    if let Some(t) = tray_params.tray.as_mut() {
                        t.in_tray = true;
                        t.notifications_sent = t.notifications_sent.saturating_add(1);
                    }
                }
            }
            UiAction::SetWeatherCity(city) => {
                let (code, display) = station_3d::life::weather_city_display(&city);
                ui.weather_city = display.clone();
                if let Some(life) = aux.life.as_deref_mut() {
                    life.weather_city = code.clone();
                    if code.is_empty() {
                        life.rain_intensity = 0.0;
                        life.storm = false;
                        life.cloud = 0.0;
                    }
                }
                if ui.backdrop == station_3d::BackdropKind::City
                    && ui.view_mode == ViewMode::Mode3D
                    && has_world
                {
                    *pending_op = match pending_op {
                        PendingWorldOp::UnloadToLite => PendingWorldOp::UnloadToLite,
                        PendingWorldOp::UnloadForTray => PendingWorldOp::UnloadForTray,
                        PendingWorldOp::Rebuild3d => PendingWorldOp::Rebuild3d,
                        _ => PendingWorldOp::SwapBackdrop(station_3d::BackdropKind::City),
                    };
                }
                if !code.is_empty() && bridge.is_live_net() {
                    spawn_open_meteo_fetch(
                        code.clone(),
                        bridge.async_tx.clone(),
                        bridge.weather_fetch_in_flight.clone(),
                        bridge.runtime_handle(),
                    );
                }
                persist_pref(&bridge, "weatherCity", json!(code));
                ui.push_toast(
                    i18n.tr("ui.topBar.weather"),
                    i18n.tr_vars("station.weatherSet", &[("city", &display)]),
                );
            }
            UiAction::SetSound(enabled) => {
                ui.sound_on = enabled;
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.enabled = enabled;
                    if enabled {
                        sfx.play_sfx(SfxKind::Click);
                    }
                }
                persist_pref(&bridge, "soundOn", json!(enabled));
            }
            UiAction::SetSfxVolume(vol) => {
                let v = vol.clamp(0.0, 1.0);
                ui.sfx_volume = v;
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.volume = v;
                }
                persist_pref(&bridge, "sfxVolume", json!(v));
            }
            UiAction::SetGpuPref(pref) => {
                ui.gpu_pref = pref;
                persist_pref(&bridge, "gpuPref", json!(pref.as_pref_str()));
                ui.push_toast(
                    "GPU Preference",
                    format!("Saved {} (applies on next launch)", pref.label()),
                );
            }
            UiAction::SetQualityTier(tier) => {
                ui.quality_tier = tier;
                if let Some(q) = quality.as_deref_mut() {
                    q.set_tier(tier);
                    ui.effective_quality = q.effective;
                } else {
                    ui.effective_quality = match tier {
                        station_3d::QualityTier::High => station_3d::EffectiveQuality::High,
                        station_3d::QualityTier::Low => station_3d::EffectiveQuality::Low,
                        station_3d::QualityTier::Medium | station_3d::QualityTier::Auto => {
                            station_3d::EffectiveQuality::Medium
                        }
                    };
                }
                persist_pref(&bridge, "quality", json!(tier.as_pref_str()));
            }
            UiAction::SetTimeMode(mode) => {
                ui.time_mode_override = mode;
                let night = mode.unwrap_or_else(|| {
                    let h = Local::now().hour();
                    !(6..18).contains(&h)
                });
                ui.night = night;
                if let Some(l) = world_params.lighting.as_mut() {
                    l.night = night;
                    l.photo_hour = None;
                    l.room_lights_off = false;
                }
                let mode_str = match mode {
                    None => "auto",
                    Some(false) => "day",
                    Some(true) => "night",
                };
                persist_pref(&bridge, "timeMode", json!(mode_str));
            }
            UiAction::SetHolidayDecor(on) => {
                ui.holiday_decor = on;
                if let Some(life) = aux.life.as_deref_mut() {
                    life.season = if on {
                        station_3d::life::SeasonTheme::from_local_today()
                    } else {
                        station_3d::life::SeasonTheme::Normal
                    };
                }
                if ui.view_mode == ViewMode::Mode3D && has_world {
                    *pending_op = PendingWorldOp::Rebuild3d;
                }
                persist_pref(&bridge, "holidayDecor", json!(on));
            }
            UiAction::SetFollowAction(on) => {
                ui.follow_action = on;
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.state.follow_action = on;
                }
                persist_pref(&bridge, "followAction", json!(on));
            }
            UiAction::SetZoneChips(on) => {
                ui.show_zone_chips = on;
                persist_pref(&bridge, "zoneChips", json!(on));
            }
            UiAction::SetAutoCam(on) => {
                ui.auto_cam = on;
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.state.auto_cam_enabled = on;
                }
                persist_pref(&bridge, "autoCam", json!(on));
            }
            UiAction::SetToolToasts(on) => {
                ui.show_tool_toasts = on;
                persist_pref(&bridge, "toolToasts", json!(on));
            }
            UiAction::SetNotifyPerm(on) => {
                ui.notify_perm = on;
                persist_pref(&bridge, "notifyPerm", json!(on));
            }
            UiAction::SetStreamerMode(on) => {
                ui.streamer_mode = on;
                persist_pref(&bridge, "streamerMode", json!(on));
                let redraw_text = ui.whiteboard_text.clone();
                if let (Some(mats), Some(imgs), Some(shared_fonts)) = (
                    world_params.materials.as_deref_mut(),
                    world_params.images.as_deref_mut(),
                    world_params.shared_fonts.as_deref_mut(),
                ) {
                    let fonts = shared_fonts.get_or_init();
                    for wb_mat in &aux.wb_q {
                        station_3d::furniture::redraw_whiteboard_surface(
                            &redraw_text,
                            ui.streamer_mode,
                            &wb_mat.0,
                            mats,
                            imgs,
                            fonts,
                        );
                    }
                }
            }
            UiAction::SetAutoCloseTray(on) => {
                ui.auto_close_tray = on;
                persist_pref(&bridge, "closeToTray", json!(on));
            }
            UiAction::SetPromptCoach(on) => {
                ui.prompt_coach_on = on;
                persist_pref(&bridge, "promptCoach", json!(on));
            }
            UiAction::SetQuarterlyDrill(on) => {
                ui.quarterly_drill_on = on;
                if let Some(drill) = aux.fire_drill.as_deref_mut() {
                    drill.enabled = on;
                    if !on && drill.phase != station_3d::DrillPhase::Idle {
                        drill.abort();
                    }
                }
                persist_pref(&bridge, "quarterlyDrill", json!(on));
            }
            UiAction::SaveModelPolicy {
                main,
                sub,
                split_enabled,
            } => {
                let norm_main = match main.trim().to_ascii_lowercase().as_str() {
                    "opus" | "sonnet" | "" => main.trim().to_ascii_lowercase(),
                    _ => String::new(),
                };
                let norm_sub = match sub.trim().to_ascii_lowercase().as_str() {
                    "sonnet" | "haiku" | "opus" | "" => sub.trim().to_ascii_lowercase(),
                    _ => String::new(),
                };
                ui.model_policy_main = norm_main.clone();
                ui.model_policy_sub = norm_sub.clone();
                ui.model_policy_split = split_enabled;
                if let BridgeBackend::AttachedHttp { action_tx, .. } = &bridge.backend {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/models",
                        body: json!({
                            "main": norm_main,
                            "sub": norm_sub,
                            "split": split_enabled,
                        }),
                        refresh: RefreshKind::None,
                        launch_toast_label: None,
                    });
                } else if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend {
                    let claude_dir = app_state.claude_dir.clone();
                    let settings_path = claude_dir.join("settings.json");
                    let real_settings =
                        std::fs::canonicalize(&settings_path).unwrap_or(settings_path);
                    let raw_set = match std::fs::read_to_string(&real_settings) {
                        Ok(t) => Some(t),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
                        Err(_) => None,
                    };
                    if let Some(raw) = raw_set
                        && let Ok(cfg) = if raw.trim().is_empty() {
                            Ok(json!({}))
                        } else {
                            serde_json::from_str::<Value>(&raw)
                        }
                    {
                        let next = station_core::state::models::with_models(
                            &cfg,
                            Some(norm_main.as_str()),
                            Some(norm_sub.as_str()),
                            None,
                        );
                        let _ = station_core::atomic::write_json_atomic(&real_settings, &next);
                    }
                    let md_path = claude_dir.join("CLAUDE.md");
                    let real_md = std::fs::canonicalize(&md_path).unwrap_or(md_path);
                    let raw_md = match std::fs::read_to_string(&real_md) {
                        Ok(t) => Some(t),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
                        Err(_) => None,
                    };
                    if let Some(raw) = raw_md {
                        let next = station_core::state::models::with_split(
                            &raw,
                            split_enabled,
                            station_core::state::models::DEFAULT_SPLIT_NOTE,
                        );
                        if next != raw {
                            let _ = station_core::atomic::write_bytes_atomic(
                                &real_md,
                                next.as_bytes(),
                            );
                        }
                    }
                }
                persist_pref(
                    &bridge,
                    "modelPolicy",
                    json!({ "main": norm_main, "sub": norm_sub, "split": split_enabled }),
                );
            }
            UiAction::SaveLoopPolicy {
                max_tries,
                max_mins,
            } => {
                let cfg = station_core::state::loops::LoopConfig {
                    on: true,
                    n: max_tries as u32,
                    min: max_mins as u32,
                }
                .normalized();
                ui.loop_max_tries = cfg.n as u8;
                ui.loop_max_mins = cfg.min as u16;
                if let BridgeBackend::AttachedHttp { action_tx, .. } = &bridge.backend {
                    let _ = action_tx.try_send(RemoteActionCmd {
                        path: "/api/loop",
                        body: json!({ "on": true, "n": cfg.n, "min": cfg.min }),
                        refresh: RefreshKind::None,
                        launch_toast_label: None,
                    });
                } else if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend
                    && let Ok(mut office) = app_state.office.lock()
                {
                    office.loops.set_config(cfg);
                }
                persist_pref(
                    &bridge,
                    "loopPolicy",
                    json!({ "on": true, "n": cfg.n, "min": cfg.min }),
                );
            }
            UiAction::SetMacApprove(on) => {
                ui.mac_approve_on = on;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/macapprove",
                            body: json!({ "on": on }),
                            refresh: RefreshKind::None,
                            launch_toast_label: None,
                        });
                    }
                    _ => {
                        let val = if !on { Value::Bool(false) } else { Value::Null };
                        if val.is_null() {
                            if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend
                                && let Ok(mut prefs) = app_state.prefs.lock()
                            {
                                let _ = prefs.set("macApprove", None);
                            } else {
                                let mut prefs = station_core::prefs::PrefsStore::load(&bridge.data_dir);
                                let _ = prefs.set("macApprove", None);
                            }
                        } else {
                            persist_pref(&bridge, "macApprove", val);
                        }
                    }
                }
            }
            UiAction::SetFarewellDays(days) => {
                ui.farewell_days = days;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/tenure",
                            body: json!({ "days": days }),
                            refresh: RefreshKind::None,
                            launch_toast_label: None,
                        });
                    }
                    _ => persist_pref(&bridge, "farewellDays", json!(days)),
                }
            }
            UiAction::SetCacheAlert(on) => {
                ui.cache_alert_on = on;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { action_tx, .. } => {
                        let _ = action_tx.try_send(RemoteActionCmd {
                            path: "/api/cache",
                            body: json!({ "nudge": on }),
                            refresh: RefreshKind::None,
                            launch_toast_label: None,
                        });
                    }
                    BridgeBackend::InProcess { app_state, .. } => {
                        if let Ok(mut prefs) = app_state.prefs.lock() {
                            let _ = prefs.set("cacheNudge", if on { Some(json!(true)) } else { None });
                        }
                    }
                    BridgeBackend::BindError { .. } => {
                        let mut prefs = station_core::prefs::PrefsStore::load(&bridge.data_dir);
                        let _ = prefs.set("cacheNudge", if on { Some(json!(true)) } else { None });
                    }
                }
            }
            UiAction::ToggleReplayRecord => {
                if !ui.replay_recording {
                    if !aux.primary_win_q.is_empty()
                        && let Some(pending_tl) = aux.pending_timelapse.as_deref_mut()
                    {
                        if pending_tl.0.is_some() {
                            return Ok(());
                        }
                        let shots_dir = bridge.data_dir.join("shots");
                        let _ = std::fs::create_dir_all(&shots_dir);
                        let ts = now_ms();
                        let ext = if cfg!(windows) { "mp4" } else { "gif" };
                        let out_name = format!("replay-{ts}.{ext}");
                        let out_path = shots_dir.join(&out_name);
                        let cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
                        if let Some(frame_tx) = spawn_timelapse_encoder_worker(
                            ClipShape::Square,
                            false,
                            out_path,
                            None,
                            i18n.tr("ui.topBar.replay"),
                            bridge.toast_tx.clone(),
                            Arc::clone(&cancel_flag),
                        ) {
                            ui.replay_recording = true;
                            ui.timelapse_recording = true;
                            ui.timelapse_progress = 0.0;
                            ui.timelapse_elapsed_sec = 0;
                            pending_tl.0 = Some(PendingTimelapseJob {
                                total_frames: if cfg!(windows) { 1800 } else { 60 },
                                captured_frames: 0,
                                frame_interval_sec: if cfg!(windows) { 1.0 / 30.0 } else { 1.0 },
                                elapsed_since_last: if cfg!(windows) { 1.0 / 30.0 } else { 1.0 },
                                frame_tx: Some(frame_tx),
                                cancel_flag,
                                is_timelapse: false,
                            });
                        }
                    } else {
                        let shots_dir = bridge.data_dir.join("shots");
                        let _ = std::fs::create_dir_all(&shots_dir);
                        let ts = now_ms();
                        let ext = if cfg!(windows) { "mp4" } else { "gif" };
                        let out_name = format!("replay-{ts}.{ext}");
                        let out_path = shots_dir.join(&out_name);
                        #[cfg(windows)]
                        let detail = match export_headless_timelapse_mp4(
                            &out_path,
                            ClipShape::Square,
                            false,
                            ui.sessions.len(),
                            30,
                            &bridge.assets_dir,
                        ) {
                            Ok(()) => format!("shots/{out_name}"),
                            Err(_) => i18n.tr("ui.photo.failed"),
                        };
                        #[cfg(not(windows))]
                        let detail = {
                            let ok = write_headless_timelapse_gif(
                                &out_path,
                                ClipShape::Square,
                                &ui,
                                world_params.shared_fonts.as_deref_mut(),
                                &bridge.assets_dir,
                            );
                            if ok {
                                format!("shots/{out_name}")
                            } else {
                                i18n.tr("ui.photo.failed")
                            }
                        };
                        ui.replay_recording = false;
                        ui.push_toast(i18n.tr("ui.topBar.replay"), detail);
                    }
                } else {
                    ui.replay_recording = false;
                    ui.timelapse_recording = false;
                    if let Some(pending_tl) = aux.pending_timelapse.as_deref_mut()
                        && let Some(mut job) = pending_tl.0.take()
                    {
                        // Close channel without cancelling so captured frames flush & mux cleanly.
                        job.frame_tx.take();
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
            }
            UiAction::FocusTourProp(step) => {
                let preset = match step {
                    0 | 1 | 6 => station_3d::camera::CameraPreset::Desks,
                    5 => station_3d::camera::CameraPreset::Meeting,
                    3 => station_3d::camera::CameraPreset::Server,
                    _ => station_3d::camera::CameraPreset::Home,
                };
                ui.camera_preset = preset;
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.fly_to_preset(preset, ui.layout);
                    ui.camera_zoom_pct = rig.zoom_pct();
                    let next_proj = rig.projection();
                    for mut proj in &mut aux.cam_q {
                        *proj = next_proj.clone();
                    }
                }
            }
            UiAction::FetchTimeline(range) => {
                ui.timeline.range = range;
                ui.timeline.loading = true;
                ui.timeline.error = None;
                match &bridge.backend {
                    BridgeBackend::AttachedHttp { query_tx, .. } => {
                        let _ = query_tx.try_send(RemoteQueryCmd::FetchTimeline(range));
                    }
                    BridgeBackend::InProcess { .. } | BridgeBackend::BindError { .. } => {
                        let now = now_ms();
                        let (from, to) = timeline_range_bounds(range, now);
                        let items =
                            station_core::state::sessions::read_replay_range(&bridge.data_dir, from, to);
                        let res = station_core::shared::timeline::build_timeline(&items, from, to, now);
                        let ds = timeline_result_to_drawer_state(range, &res);
                        if range == TimelineRange::Today {
                            ui.waited_today_mins = (ds.wait_ms / 60_000) as u32;
                        }
                        ui.timeline = ds;
                    }
                }
            }
            UiAction::ReplaySeekTimestampMs(ts_ms) => {
                let target_ms = ts_ms.max(0) as u64;
                if let Some(rep) = aux.replay.as_deref_mut() {
                    if rep.events.is_empty() {
                        let rep_range = match ui.timeline.range {
                            TimelineRange::OneHour => ReplayRange::H1,
                            TimelineRange::ThreeHours => ReplayRange::H3,
                            TimelineRange::Today => ReplayRange::Today,
                            TimelineRange::Yesterday => ReplayRange::Yesterday,
                        };
                        load_replay_range_into_state(&bridge.data_dir, rep_range, rep);
                        ui.replay_heatmap = build_replay_heatmap(rep, 24);
                    }
                    let frac = if rep.end_ms > rep.start_ms {
                        ((target_ms.saturating_sub(rep.start_ms)) as f32
                            / (rep.end_ms - rep.start_ms) as f32)
                            .clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    rep.active = true;
                    rep.playing = false;
                    rep.scrub(frac);
                    apply_replay_snapshot_to_ui(rep, ui);
                    project_replay_world_effects(
                        rep,
                        aux.life.as_deref_mut(),
                        aux.incidents.as_deref_mut(),
                    );
                    ui.replay_active = true;
                    ui.replay_progress = frac;
                }
            }
            UiAction::ExportTimelineCsv => {
                let csv = station_ui::drawers::modals::export_timeline_csv(&ui.timeline.spans);
                let out_path = bridge.data_dir.join("agents-station-timeline.csv");
                let _ = std::fs::write(&out_path, csv);
                let count_s = ui.timeline.spans.len().to_string();
                let msg = i18n.tr_vars("timeline.csvSaved", &[("n", count_s.as_str())]);
                ui.push_toast(i18n.tr("ui.timeline.title"), msg);
            }
            UiAction::SelectCameraPreset(preset) => {
                ui.camera_preset = preset;
                ui.first_person = false;
                ui.fp_near_label = None;
                ui.fp_billiards = None;
                ui.fp_fade_alpha = 0.0;
                if let Some(fp) = aux.fp_ctrl.as_deref_mut() {
                    fp.active = false;
                    fp.return_to_office_now(&LayoutSpec::for_layout(ui.layout));
                }
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.fly_to_preset(preset, ui.layout);
                    ui.camera_zoom_pct = rig.zoom_pct();
                    let next_proj = rig.projection();
                    for mut proj in &mut aux.cam_q {
                        *proj = next_proj.clone();
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
            }
            UiAction::ZoomCamera(factor) => {
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.glide_zoom_by(factor);
                    ui.camera_zoom_pct = rig.zoom_pct();
                }
            }
            UiAction::ResetCameraZoom => {
                ui.camera_zoom_pct = 100;
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.glide_reset_zoom();
                    ui.camera_zoom_pct = rig.zoom_pct();
                }
            }
            UiAction::ToggleFullscreenStage => {
                if ui.fullscreen_stage {
                    ui.photo_mode = false;
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
            }
            UiAction::SetPhotoMode(enabled) => {
                ui.photo_mode = enabled;
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.set_photo_mode(enabled);
                }
                if !enabled {
                    ui.photo_capture_hide_frames = 0;
                    if let Some(pending) = aux.pending_photo.as_deref_mut() {
                        pending.0 = None;
                    }
                    if let Some(rig) = aux.camera_rig.as_deref() {
                        let next_proj = rig.projection();
                        for mut proj in &mut aux.cam_q {
                            *proj = next_proj.clone();
                        }
                    }
                } else {
                    ui.active_place_card = None;
                    if let Some(rig) = aux.camera_rig.as_deref_mut()
                        && rig.first_person
                    {
                        rig.first_person = false;
                        ui.first_person = false;
                        ui.fp_near_label = None;
                        ui.fp_billiards = None;
                        ui.fp_fade_alpha = 0.0;
                        if let Some(fp) = aux.fp_ctrl.as_deref_mut() {
                            fp.active = false;
                            fp.return_to_office_now(&LayoutSpec::for_layout(ui.layout));
                        }
                        let next_proj = rig.projection();
                        for mut proj in &mut aux.cam_q {
                            *proj = next_proj.clone();
                        }
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
            }
            UiAction::SetPhotoTimeAuto => {
                let night = is_night_for_hour(Local::now().hour());
                ui.night = night;
                if let Some(l) = world_params.lighting.as_mut() {
                    l.night = night;
                    l.photo_hour = None;
                }
            }
            UiAction::CapturePhoto {
                size,
                show_names,
                show_mark,
            } => {
                ui.photo_size = size;
                ui.photo_show_names = show_names;
                ui.photo_show_mark = show_mark;
                let shots_dir = bridge.data_dir.join("shots");
                let _ = std::fs::create_dir_all(&shots_dir);
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Shutter);
                }
                if let Some(primary_ent) = aux.primary_win_q.iter().next()
                    && let Some(pending) = aux.pending_photo.as_deref_mut()
                {
                    let (win_w, win_h) = tray_params
                        .windows
                        .get(primary_ent)
                        .map(|w| (w.width().max(1.0), w.height().max(1.0)))
                        .unwrap_or((1280.0, 720.0));
                    let tags: Vec<station_canvas2d::PhotoNameTag> = ui
                        .projected_labels
                        .iter()
                        .filter(|l| l.kind == ProjectedLabelKind::WorkerTag && !l.behind_camera)
                        .map(|l| station_canvas2d::PhotoNameTag {
                            x_norm: (l.screen_pos.x / win_w).clamp(0.05, 0.95),
                            y_norm: (l.screen_pos.y / win_h).clamp(0.05, 0.95),
                            text: l.text.clone(),
                            dot_rgba: Some([l.accent.r(), l.accent.g(), l.accent.b(), 255]),
                        })
                        .collect();
                    // Hide PhotoBar HUD for the capture frame, then screenshot + scale + paint overlays off-thread.
                    ui.photo_capture_hide_frames = 2;
                    pending.0 = Some(PendingPhotoJob {
                        size,
                        shots_dir,
                        assets_dir: bridge.assets_dir.clone(),
                        title: i18n.tr("ui.photo.label"),
                        show_names,
                        show_mark,
                        tags,
                        frames_until_shoot: 1,
                    });
                } else {
                    let fname = format!("photostrip-{}.png", now_ms());
                    let shot_path = shots_dir.join(&fname);
                    let _ = save_photostrip_png(
                        &shot_path,
                        &ui,
                        &i18n,
                        world_params.shared_fonts.as_deref_mut(),
                        &bridge.assets_dir,
                    );
                    ui.push_toast(i18n.tr("ui.photo.label"), format!("shots/{fname}"));
                }
            }
            UiAction::TriggerTimelapseClip { shape, music } => {
                if ui.timelapse_recording
                    || aux
                        .pending_timelapse
                        .as_deref()
                        .is_some_and(|p| p.0.is_some())
                {
                    return Ok(());
                }
                ui.clip_shape = shape;
                ui.clip_music = music;
                let shots_dir = bridge.data_dir.join("shots");
                let _ = std::fs::create_dir_all(&shots_dir);
                let shape_tag = match shape {
                    ClipShape::Square => "1x1",
                    ClipShape::Tall => "9x16",
                };
                let ts = now_ms();
                let ext = if cfg!(windows) { "mp4" } else { "gif" };
                let out_name = format!("timelapse-15s-{shape_tag}-{ts}.{ext}");
                let out_path = shots_dir.join(&out_name);
                let wav_name = format!("timelapse-15s-{shape_tag}-{ts}.wav");
                let wav_path = (!cfg!(windows) && music).then(|| shots_dir.join(&wav_name));

                if !aux.primary_win_q.is_empty()
                    && let Some(pending_tl) = aux.pending_timelapse.as_deref_mut()
                {
                    let cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    if let Some(frame_tx) = spawn_timelapse_encoder_worker(
                        shape,
                        music,
                        out_path,
                        wav_path,
                        i18n.tr("ui.clip.button"),
                        bridge.toast_tx.clone(),
                        Arc::clone(&cancel_flag),
                    ) {
                        ui.timelapse_recording = true;
                        ui.timelapse_progress = 0.0;
                        ui.timelapse_elapsed_sec = 0;
                        pending_tl.0 = Some(PendingTimelapseJob {
                            total_frames: if cfg!(windows) { 450 } else { 15 },
                            captured_frames: 0,
                            frame_interval_sec: if cfg!(windows) { 1.0 / 30.0 } else { 1.0 },
                            elapsed_since_last: if cfg!(windows) { 1.0 / 30.0 } else { 1.0 },
                            frame_tx: Some(frame_tx),
                            cancel_flag,
                            is_timelapse: true,
                        });
                    }
                } else {
                    #[cfg(windows)]
                    let detail = match export_headless_timelapse_mp4(
                        &out_path,
                        shape,
                        music,
                        ui.sessions.len(),
                        60,
                        &bridge.assets_dir,
                    ) {
                        Ok(()) => format!("shots/{out_name}"),
                        Err(_) => i18n.tr("ui.photo.failed"),
                    };
                    #[cfg(not(windows))]
                    let detail = {
                        let gif_ok = write_headless_timelapse_gif(
                            &out_path,
                            shape,
                            &ui,
                            world_params.shared_fonts.as_deref_mut(),
                            &bridge.assets_dir,
                        );
                        let wav_ok = wav_path
                            .as_deref()
                            .is_some_and(write_timelapse_wav_if_enabled);
                        if gif_ok && wav_ok {
                            format!("shots/{out_name} + shots/{wav_name}")
                        } else {
                            format!("shots/{out_name}")
                        }
                    };
                    ui.push_toast(i18n.tr("ui.clip.button"), detail);
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Ding);
                }
            }
            UiAction::CancelTimelapseClip => {
                ui.replay_recording = false;
                ui.timelapse_recording = false;
                ui.timelapse_progress = 0.0;
                ui.timelapse_elapsed_sec = 0;
                if let Some(pending_tl) = aux.pending_timelapse.as_deref_mut()
                    && let Some(mut job) = pending_tl.0.take()
                {
                    job.cancel_flag
                        .store(true, std::sync::atomic::Ordering::Release);
                    job.frame_tx.take();
                }
                ui.push_toast(i18n.tr("ui.clip.button"), i18n.tr("ui.clip.canceled"));
            }
            UiAction::ToggleCameraFp => {
                if let Some(rig) = aux.camera_rig.as_deref_mut() {
                    rig.first_person = !rig.first_person;
                    ui.first_person = rig.first_person;
                    if let Some(fp) = aux.fp_ctrl.as_deref_mut() {
                        fp.active = rig.first_person;
                        if !fp.active {
                            fp.activity = station_3d::FirstPersonActivity::Walking;
                            fp.near_prompt = None;
                            fp.fade_alpha = 0.0;
                            if fp.on_street {
                                fp.return_to_office_now(&LayoutSpec::for_layout(ui.layout));
                            }
                        }
                    }
                    let next_proj = rig.projection();
                    for mut proj in &mut aux.cam_q {
                        *proj = next_proj.clone();
                    }
                } else {
                    ui.first_person = !ui.first_person;
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
            }
            UiAction::TriggerFirstPersonInteract => {
                if let Some(fp) = aux.fp_ctrl.as_deref_mut() {
                    fp.interact_requested = true;
                } else if let Some(label) = ui.fp_near_label.clone() {
                    if let Some(sfx) = aux.sfx.as_deref_mut() {
                        sfx.play_sfx(SfxKind::Pop);
                    }
                    ui.push_toast(i18n.tr("ui.firstPersonHud.title"), label);
                }
            }
            UiAction::ToggleDemo => {
                ui.demo_running = !ui.demo_running;
                if ui.demo_running {
                    let demo_seed = UiState::with_demo_seed(ui.layout, ui.backdrop, ui.night);
                    ui.pending_perms = demo_seed.pending_perms;
                    ui.feed = demo_seed.feed;
                    ui.chat = demo_seed.chat;
                    ui.burn = demo_seed.burn;
                    if let Some(sim) = aux.demo.as_deref_mut() {
                        sim.start();
                        sync_demo_sessions_to_ui(sim, ui);
                        ui.selected_session = ui.sessions.first().map(|s| s.id.clone());
                    } else {
                        ui.sessions = demo_seed.sessions;
                        ui.selected_session = demo_seed.selected_session;
                    }
                    if let Some(sfx) = aux.sfx.as_deref_mut() {
                        sfx.play_sfx(SfxKind::Ding);
                    }
                    ui.push_toast(i18n.tr("station.demoChip"), i18n.tr("station.demoOn"));
                } else {
                    if let Some(sim) = aux.demo.as_deref_mut() {
                        sim.stop();
                    }
                    // Reset demo-induced workflow life state cleanly so nothing spills into live mode
                    if let Some(pb) = aux.postbox.as_deref_mut() {
                        *pb = station_3d::PostboxState::default();
                    }
                    if let Some(inc) = aux.incidents.as_deref_mut() {
                        *inc = station_3d::IncidentState::default();
                    }
                    if let Some(tb) = aux.tests_board.as_deref_mut() {
                        *tb = station_3d::TestsBoardState::default();
                    }
                    if let Some(l) = aux.life.as_deref_mut() {
                        l.incident_active = false;
                    }
                    ui.sessions.clear();
                    ui.pending_perms.clear();
                    ui.feed.clear();
                    ui.selected_session = None;
                    if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend {
                        sync_office_core_to_ui(app_state, &bridge.dismissed_ci_ids, ui);
                    } else if let BridgeBackend::AttachedHttp { snapshot, .. } = &bridge.backend {
                        let snap = snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        apply_remote_snapshot_to_ui(&snap, ui);
                    }
                    ui.push_toast(i18n.tr("station.demoChip"), i18n.tr("station.demoOff"));
                }
            }
            UiAction::ToggleReplay => {
                let enable = !ui.replay_active;
                ui.replay_active = enable;
                ui.replay_playing = enable;
                if let Some(rep) = aux.replay.as_deref_mut() {
                    if enable {
                        if rep.events.is_empty() {
                            load_replay_range_into_state(&bridge.data_dir, ui.replay_range, rep);
                        }
                        rep.speed = ui.replay_speed.max(1.0);
                        rep.active = true;
                        rep.playing = true;
                        ui.replay_heatmap = build_replay_heatmap(rep, 24);
                        apply_replay_snapshot_to_ui(rep, ui);
                        project_replay_world_effects(
                            rep,
                            aux.life.as_deref_mut(),
                            aux.incidents.as_deref_mut(),
                        );
                        ui.replay_active = true;
                    } else {
                        rep.restore_live();
                        if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend {
                            sync_office_core_to_ui(app_state, &bridge.dismissed_ci_ids, ui);
                        } else if let BridgeBackend::AttachedHttp { snapshot, .. } = &bridge.backend {
                            let snap = snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone();
                            apply_remote_snapshot_to_ui(&snap, ui);
                        }
                        clear_replay_world_effects(
                            aux.life.as_deref_mut(),
                            aux.incidents.as_deref_mut(),
                        );
                        rep.needs_live_restore = false;
                    }
                }
                let replay_msg = if ui.replay_active {
                    i18n.tr("replay.conn")
                } else {
                    i18n.tr("ui.replayBar.backToLive")
                };
                ui.push_toast(i18n.tr("ui.replayBar.label"), replay_msg);
            }
            UiAction::ReplayTogglePlay => {
                if let Some(rep) = aux.replay.as_deref_mut() {
                    rep.playing = ui.replay_playing;
                    rep.active = ui.replay_active;
                }
            }
            UiAction::ReplayScrub(frac) => {
                ui.replay_progress = frac.clamp(0.0, 1.0);
                if let Some(rep) = aux.replay.as_deref_mut() {
                    rep.scrub(ui.replay_progress);
                    apply_replay_snapshot_to_ui(rep, ui);
                    project_replay_world_effects(
                        rep,
                        aux.life.as_deref_mut(),
                        aux.incidents.as_deref_mut(),
                    );
                    ui.replay_active = true;
                }
            }
            UiAction::ReplaySetSpeed(speed) => {
                ui.replay_speed = speed.clamp(1.0, 120.0);
                if let Some(rep) = aux.replay.as_deref_mut() {
                    rep.speed = ui.replay_speed;
                }
            }
            UiAction::ReplaySetRange(range) => {
                ui.replay_range = range;
                if let Some(rep) = aux.replay.as_deref_mut() {
                    load_replay_range_into_state(&bridge.data_dir, range, rep);
                    rep.speed = ui.replay_speed.max(1.0);
                    rep.active = true;
                    ui.replay_heatmap = build_replay_heatmap(rep, 24);
                    apply_replay_snapshot_to_ui(rep, ui);
                    project_replay_world_effects(
                        rep,
                        aux.life.as_deref_mut(),
                        aux.incidents.as_deref_mut(),
                    );
                    ui.replay_active = true;
                }
            }
            UiAction::ReplayClose => {
                ui.replay_active = false;
                ui.replay_playing = false;
                if let Some(rep) = aux.replay.as_deref_mut() {
                    rep.restore_live();
                }
                if let BridgeBackend::InProcess { app_state, .. } = &bridge.backend {
                    sync_office_core_to_ui(app_state, &bridge.dismissed_ci_ids, ui);
                } else if let BridgeBackend::AttachedHttp { snapshot, .. } = &bridge.backend {
                    let snap = snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    apply_remote_snapshot_to_ui(&snap, ui);
                }
                clear_replay_world_effects(
                    aux.life.as_deref_mut(),
                    aux.incidents.as_deref_mut(),
                );
                if let Some(rep) = aux.replay.as_deref_mut() {
                    rep.needs_live_restore = false;
                }
            }
            UiAction::OpenPlaceCard(place_id) => {
                match place_id.as_str() {
                    "server" => {
                        ui.active_place_card = None;
                        ui.active_drawer = ActiveDrawer::System;
                    }
                    "board" => {
                        ui.active_place_card = None;
                        ui.active_drawer = ActiveDrawer::Whiteboard;
                    }
                    _ => {
                        ui.active_place_card = Some(build_place_card_info(&place_id, &ui, &i18n));
                    }
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Click);
                }
            }
            UiAction::ClosePlaceCard => {
                ui.active_place_card = None;
            }
            UiAction::TriggerPlaceAction {
                place_id,
                action_id,
            } => {
                match action_id.as_str() {
                    "focus_meeting" => {
                        if let Some(rig) = aux.camera_rig.as_deref_mut() {
                            rig.apply_preset(station_3d::CameraPreset::Meeting, ui.layout);
                            ui.camera_preset = station_3d::CameraPreset::Meeting;
                            ui.camera_zoom_pct = rig.zoom_pct();
                            let next_proj = rig.projection();
                            for mut proj in &mut aux.cam_q {
                                *proj = next_proj.clone();
                            }
                        }
                    }
                    "focus_desks" => {
                        if let Some(rig) = aux.camera_rig.as_deref_mut() {
                            rig.apply_preset(station_3d::CameraPreset::Desks, ui.layout);
                            ui.camera_preset = station_3d::CameraPreset::Desks;
                            ui.camera_zoom_pct = rig.zoom_pct();
                            let next_proj = rig.projection();
                            for mut proj in &mut aux.cam_q {
                                *proj = next_proj.clone();
                            }
                        }
                    }
                    "cat" => {
                        if let Some(sfx) = aux.sfx.as_deref_mut() {
                            sfx.play_sfx(SfxKind::Meow);
                        }
                        ui.push_toast(i18n.tr("places.lounge.title"), i18n.tr("places.lounge.cat"));
                    }
                    "rocket" | "test_launch" => {
                        if let Some(rq) = aux.rocket_queue.as_deref_mut() {
                            rq.pending = true;
                        }
                        if let Some(sfx) = aux.sfx.as_deref_mut() {
                            sfx.play_sfx(SfxKind::Deploy);
                        }
                        ui.push_toast(
                            i18n.tr("places.deploy.title"),
                            i18n.tr("places.deploy.test"),
                        );
                    }
                    "reprint" => {
                        if let Some(sfx) = aux.sfx.as_deref_mut() {
                            sfx.play_sfx(SfxKind::Print);
                        }
                        ui.push_toast(
                            i18n.tr("places.printer.title"),
                            i18n.tr("places.printer.turnDone"),
                        );
                    }
                    _ => {
                        if let Some(sfx) = aux.sfx.as_deref_mut() {
                            sfx.play_sfx(SfxKind::Brew);
                        }
                        ui.push_toast(
                            i18n.tr(place_title_i18n_key(&place_id)),
                            i18n.tr("places.coffee.brew"),
                        );
                    }
                }
            }
            UiAction::TriggerFireDrill => {
                if let Some(drill) = aux.fire_drill.as_deref_mut() {
                    let sim_secs = drill.sim_secs;
                    drill.trigger(sim_secs);
                }
                if let Some(sfx) = aux.sfx.as_deref_mut() {
                    sfx.play_sfx(SfxKind::Alarm);
                }
                ui.push_toast(i18n.tr("life.drill.where"), i18n.tr("life.drill.call"));
            }
        other => return Err(other),
    }
    Ok(())
}
