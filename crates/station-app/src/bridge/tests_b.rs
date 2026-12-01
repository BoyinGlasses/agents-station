#![allow(unused_imports)]
use super::*;
use super::tests_a::*;

#[test]
fn camera_toolbar_actions_wire_presets_zoom_and_replay_without_stubs() {
    let dir = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let i18n = I18nStore::load_from_assets(&assets, "vi");
    let spec = LayoutSpec::for_layout(station_3d::OfficeLayout::Pro);
    let rig = station_3d::camera::CameraRig::from_layout(&spec);

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(i18n)
        .insert_resource(UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(rig)
        .insert_resource(station_3d::replay::ReplayState::default())
        .add_event::<station_3d::WorkerSelected>()
        .add_event::<station_3d::interact::PropActivated>()
        .add_event::<AppExit>()
        .add_plugins(LiveServerBridgePlugin {
            data_dir: dir.path().to_path_buf(),
            assets_dir: assets,
            host: "127.0.0.1".to_owned(),
            port: 0,
            start_http: false,
        });
    app.world_mut()
        .spawn((station_3d::camera::MainOfficeCamera, Projection::default()));

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SelectCameraPreset(station_3d::CameraPreset::Meeting));
        ui.push_action(UiAction::ZoomCamera(1.2));
        ui.push_action(UiAction::OpenPlaceCard("meeting".to_owned()));
        ui.push_action(UiAction::ReplaySetSpeed(4.0));
    }
    app.update();

    let ui = app.world().resource::<UiState>();
    let rig = app.world().resource::<station_3d::camera::CameraRig>();
    assert_eq!(rig.active_preset, station_3d::CameraPreset::Meeting);
    assert_eq!(ui.camera_preset, station_3d::CameraPreset::Meeting);
    assert!(rig.zoom_pct() > 200);
    assert_eq!(ui.active_place_card.as_ref().map(|c| c.place_id.as_str()), Some("meeting"));
    assert!((app.world().resource::<station_3d::replay::ReplayState>().speed - 4.0).abs() < 0.01);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::ResetCameraZoom);
        ui.push_action(UiAction::ClosePlaceCard);
    }
    app.update();
    assert_eq!(app.world().resource::<station_3d::camera::CameraRig>().zoom_pct(), 100);
    assert!(app.world().resource::<UiState>().active_place_card.is_none());
}

#[test]
fn all_interactive_props_resolve_valid_fp_near_i18n_keys_in_en_vi_th() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let all_props = [
        ("whiteboard", "office"),
        ("cat", "lounge"),
        ("tv", "server"),
        ("arcade", "lounge"),
        ("aquarium", "lounge"),
        ("game-tv", "lounge"),
        ("billiards", "lounge"),
        ("karaoke", "lounge"),
        ("duty-board", "pantry"),
        ("printer", "office"),
        ("neon", "office"),
        ("dev-servers", "server"),
        ("vacuum", "office"),
    ];
    for lang in ["en", "vi", "th"] {
        let i18n = I18nStore::load_from_assets(&assets, lang);
        for (prop_id, prop_place) in all_props {
            let key = fp_prop_i18n_key(prop_id, prop_place);
            let text = i18n.tr(key);
            assert!(
                !text.is_empty() && text != key && !text.starts_with("places."),
                "lang={lang} prop=({prop_id},{prop_place}) leaked raw i18n key '{key}' -> '{text}'"
            );
        }
        for place in ["pantry", "office", "meeting", "coffee", "lounge", "deploy", "library", "director"] {
            let tkey = place_title_i18n_key(place);
            let title = i18n.tr(tkey);
            assert!(
                !title.is_empty() && title != tkey,
                "lang={lang} place={place} leaked raw title key '{tkey}'"
            );
        }
        // Verify FirstPersonPrompt labels for lift, walk-in shops, billiards, and tv-games never leak raw keys
        let prompts = [
            station_3d::FirstPersonPrompt::LiftToStreet { stairs: false },
            station_3d::FirstPersonPrompt::LiftToStreet { stairs: true },
            station_3d::FirstPersonPrompt::LiftToOffice,
            station_3d::FirstPersonPrompt::ShopTake {
                chain: "cong",
                shop_name: "Cộng Cà Phê",
                item_id: "cotDuaCaPhe",
                price_k: 55,
                carry: station_3d::PropKind::Coffee,
            },
            station_3d::FirstPersonPrompt::ShopPay {
                chain: "cong",
                shop_name: "Cộng Cà Phê",
                default_item_id: "suaChuaCaPhe",
                default_price_k: 45,
                default_carry: station_3d::PropKind::Coffee,
                basket_count: 1,
                basket_total_k: 55,
            },
            station_3d::FirstPersonPrompt::ShopSit {
                shop_name: "Cộng Cà Phê",
                seat_pos: Vec2::ZERO,
                seat_yaw: 0.0,
                is_stool: true,
            },
            station_3d::FirstPersonPrompt::ShopClosed {
                shop_name: "Bách Hóa Xanh",
                opens_at: "06:30",
            },
            station_3d::FirstPersonPrompt::BilliardsPlay,
            station_3d::FirstPersonPrompt::TvGamesPlay,
        ];
        for p in &prompts {
            let lbl = fp_prompt_to_label(p, &i18n);
            assert!(
                !lbl.is_empty() && !lbl.starts_with("fp.") && !lbl.starts_with("props."),
                "lang={lang} prompt={p:?} leaked raw key -> '{lbl}'"
            );
        }
    }
}

#[test]
fn photo_time_auto_restores_clock_driven_lighting_and_capture_hides_photobar() {
    assert!(is_night_for_hour(0));
    assert!(is_night_for_hour(5));
    assert!(!is_night_for_hour(6));
    assert!(!is_night_for_hour(12));
    assert!(!is_night_for_hour(17));
    assert!(is_night_for_hour(18));
    assert!(is_night_for_hour(23));

    assert_eq!(PhotoSize::Screen.target_dimensions(1280, 720), (1280, 720));
    assert_eq!(PhotoSize::Fhd.target_dimensions(1280, 720), (1920, 1080));
    assert_eq!(PhotoSize::Uhd4k.target_dimensions(1280, 720), (3840, 2160));

    let dir = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let i18n = I18nStore::load_from_assets(&assets, "en");
    let expected_night = is_night_for_hour(Local::now().hour());

    let lite_bg = Color::srgb(0.06, 0.075, 0.105);
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor(lite_bg))
        .insert_resource(station_3d::lights::LightingState {
            night: !expected_night,
            photo_hour: Some(22.0),
            room_lights_off: false,
        })
        .insert_resource(i18n)
        .insert_resource(UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            !expected_night,
        ))
        .add_event::<station_3d::WorkerSelected>()
        .add_event::<station_3d::interact::PropActivated>()
        .add_event::<AppExit>()
        .add_systems(
            Update,
            station_3d::lights::sync_lighting_system.in_set(station_3d::LightingSyncSet),
        )
        .add_plugins(LiveServerBridgePlugin {
            data_dir: dir.path().to_path_buf(),
            assets_dir: assets,
            host: "127.0.0.1".to_owned(),
            port: 0,
            start_http: false,
        });
    app.world_mut().spawn((Window::default(), PrimaryWindow));

    // 1. SetPhotoTimeAuto restores real clock-driven day/night state, clears photo_hour,
    // and preserves Lite2D ClearColor when no MainOfficeCamera is present.
    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::SetPhotoTimeAuto);
    app.update();
    assert_eq!(app.world().resource::<UiState>().night, expected_night);
    let lighting = app.world().resource::<station_3d::lights::LightingState>();
    assert_eq!(lighting.night, expected_night);
    assert_eq!(lighting.photo_hour, None);
    assert_eq!(
        app.world().resource::<ClearColor>().0,
        lite_bg,
        "Lite2D ClearColor must remain untouched when MainOfficeCamera is absent"
    );

    // 1b. With MainOfficeCamera present, ToggleNight syncs ClearColor on the EXACT same frame
    // via process_ui_actions.before(LightingSyncSet).
    let spec = LayoutSpec::for_layout(station_3d::OfficeLayout::Pro);
    let mut cmds = app.world_mut().commands();
    station_3d::camera::spawn_office_camera(&mut cmds, &spec);
    app.world_mut().flush();
    app.world_mut().resource_mut::<station_3d::lights::LightingState>().photo_hour = Some(10.0);
    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::ToggleNight(true));
    app.update();
    assert_eq!(app.world().resource::<station_3d::lights::LightingState>().photo_hour, None);
    assert_eq!(
        app.world().resource::<ClearColor>().0,
        station_3d::palette::srgb_hex("#121724"),
        "ToggleNight must sync 3D ClearColor on the same frame via LightingSyncSet ordering"
    );

    // 2. CapturePhoto hides PhotoBar first, then spawns Screenshot on the clean frame.
    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::CapturePhoto {
            size: PhotoSize::Fhd,
            show_names: true,
            show_mark: true,
        });
    app.update();
    assert!(
        app.world().resource::<UiState>().photo_capture_hide_frames >= 1,
        "PhotoBar must be hidden on capture frame before screenshot runs"
    );
    assert_eq!(
        app.world_mut().query::<&Screenshot>().iter(app.world()).count(),
        0,
        "Screenshot must wait 1 clean frame so PhotoBar HUD is not captured"
    );

    // Frame 2 decrements wait; Frame 3 spawns Screenshot while PhotoBar is still hidden (hide_frames == 1).
    app.update();
    app.update();
    assert_eq!(
        app.world_mut().query::<&Screenshot>().iter(app.world()).count(),
        1,
        "Screenshot must spawn cleanly once PhotoBar is hidden"
    );
    assert_eq!(
        app.world().resource::<UiState>().photo_capture_hide_frames,
        1,
        "PhotoBar must remain hidden during the screenshot frame itself"
    );

    // Frame 4 restores PhotoBar cleanly after the capture frame completes.
    app.update();
    assert_eq!(
        app.world().resource::<UiState>().photo_capture_hide_frames,
        0,
        "PhotoBar must reappear after capture frame completes"
    );
}

#[test]
fn task5_approval_cards_and_session_drawer_actions_wire_end_to_end_in_process() {
    let dir = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let i18n = I18nStore::load_from_assets(&assets, "en");

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(i18n)
        .insert_resource(UiState::default())
        .add_event::<station_3d::WorkerSelected>()
        .add_event::<station_3d::interact::PropActivated>()
        .add_event::<AppExit>()
        .add_plugins(LiveServerBridgePlugin {
            data_dir: dir.path().to_path_buf(),
            assets_dir: assets,
            host: "127.0.0.1".to_owned(),
            port: 0,
            start_http: false,
        });

    let app_state = app
        .world()
        .resource::<LiveServerBridge>()
        .in_process_state()
        .expect("InProcess state");

    // Register AskUserQuestion, ExitPlanMode, and Denied holds + a red CI card
    let (tx_ask, mut rx_ask) = tokio::sync::oneshot::channel();
    let (tx_plan, mut rx_plan) = tokio::sync::oneshot::channel();
    let (tx_den, mut rx_den) = tokio::sync::oneshot::channel();
    let ci_id = {
        let mut office = app_state.office.lock().unwrap();
        office.register_hold_with_input(
            station_core::state::sessions::PendingPerm {
                id: "ask-1".to_owned(),
                sess: "s1".to_owned(),
                name: "claude".to_owned(),
                kind: "ask".to_owned(),
                tool_type: "ask".to_owned(),
                label: "Question".to_owned(),
                detail: "Which DB?".to_owned(),
                danger: None,
                created_at: now_ms(),
            },
            tx_ask,
            Some(json!({ "questions": [{ "question": "Which DB?", "options": [{ "label": "SQLite" }] }] })),
        );
        office.register_hold_with_input(
            station_core::state::sessions::PendingPerm {
                id: "plan-1".to_owned(),
                sess: "s1".to_owned(),
                name: "claude".to_owned(),
                kind: "plan".to_owned(),
                tool_type: "plan".to_owned(),
                label: "Plan".to_owned(),
                detail: "## Plan".to_owned(),
                danger: None,
                created_at: now_ms(),
            },
            tx_plan,
            Some(json!({ "plan": "## Plan" })),
        );
        office.register_hold(
            station_core::state::sessions::PendingPerm {
                id: "den-1".to_owned(),
                sess: "s1".to_owned(),
                name: "claude".to_owned(),
                kind: "denied".to_owned(),
                tool_type: "bash".to_owned(),
                label: "git push".to_owned(),
                detail: "git push".to_owned(),
                danger: None,
                created_at: now_ms(),
            },
            tx_den,
        );
        let card = office.chat.ci_card(
            "s1",
            "claude",
            json!({ "state": "red", "wf": "Rust CI", "repo": "agents-station", "branch": "main", "sid": "s1" }),
            now_ms(),
        );
        card.id
    };

    // Verify snapshot_json exposes tool_input for ask/plan holds
    let snap = app_state.office.lock().unwrap().snapshot_json(true, "en");
    let ask_wire = snap["perms"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "ask-1")
        .expect("ask-1 in snapshot");
    assert!(ask_wire.get("tool_input").is_some());

    // Emit all Task 5 UiActions
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        let mut ans = serde_json::Map::new();
        ans.insert("Which DB?".to_owned(), Value::String("SQLite".to_owned()));
        ui.push_action(UiAction::SubmitAskAnswers {
            id: "ask-1".to_owned(),
            answers: ans,
        });
        ui.push_action(UiAction::DecidePlan {
            id: "plan-1".to_owned(),
            approve: false,
            feedback: "Add tests".to_owned(),
        });
        ui.push_action(UiAction::DecideDenied {
            id: "den-1".to_owned(),
            retry: true,
        });
        ui.push_action(UiAction::AddSessionPin {
            session_id: "s1".to_owned(),
            text: "Keep zero warnings".to_owned(),
        });
        ui.push_action(UiAction::SteerSession {
            session_id: "s1".to_owned(),
            text: "Also check clippy".to_owned(),
        });
        ui.push_action(UiAction::CiFix { id: ci_id.clone() });
    }
    app.update();

    let ask_resp = rx_ask.try_recv().expect("ask hold resolved");
    assert_eq!(
        ask_resp["hookSpecificOutput"]["updatedInput"]["answers"]["Which DB?"],
        "SQLite"
    );
    let plan_resp = rx_plan.try_recv().expect("plan hold resolved");
    assert_eq!(plan_resp["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_eq!(
        plan_resp["hookSpecificOutput"]["permissionDecisionReason"],
        "Add tests"
    );
    let den_resp = rx_den.try_recv().expect("denied hold resolved");
    assert_eq!(den_resp["hookSpecificOutput"]["retry"], true);

    {
        let office = app_state.office.lock().unwrap();
        assert_eq!(
            office.pins.get("s1").map(|v| v.as_slice()),
            Some(&["Keep zero warnings".to_owned()][..])
        );
        let ci_msg = office.chat.by_id(&ci_id).expect("ci card");
        assert!(ci_msg.ci.as_ref().unwrap().get("fix").is_some());
    }
    assert!(
        app_state.steer_queue.lock().unwrap().take("s1").is_some(),
        "SteerSession must enqueue steer note"
    );

    // Remove pin
    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::RemoveSessionPin {
            session_id: "s1".to_owned(),
            index: 0,
        });
    app.update();
    assert!(!app_state.office.lock().unwrap().pins.contains_key("s1"));
}

#[test]
fn in_process_sync_redacts_and_clips_tool_input_and_rejects_busy_undo() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let app_state = match &bridge.backend {
        BridgeBackend::InProcess { app_state, .. } => app_state.clone(),
        _ => panic!("expected InProcess, got {:?}", bridge.mode()),
    };

    let target_file = dir.path().join("kept.txt");
    std::fs::write(&target_file, "v1").unwrap();

    let (tx, _rx) = tokio::sync::oneshot::channel();
    {
        let mut office = app_state.office.lock().unwrap();
        office.ingest_raw_event(json!({
            "session_id": "s-busy",
            "hook_event_name": "SessionStart",
            "cwd": dir.path().to_string_lossy()
        }));
        office.ingest_raw_event(json!({
            "session_id": "s-busy",
            "hook_event_name": "UserPromptSubmit",
            "prompt": "edit kept.txt"
        }));
        office.ingest_raw_event(json!({
            "session_id": "s-busy",
            "hook_event_name": "PreToolUse",
            "tool_name": "Edit",
            "tool_input": { "file_path": target_file.to_string_lossy() }
        }));
        std::fs::write(&target_file, "v2").unwrap();

        let huge = "plan step line\n".repeat(1500);
        office.register_hold_with_input(
            station_core::state::sessions::PendingPerm {
                id: "plan-secret".to_owned(),
                sess: "s-busy".to_owned(),
                name: "claude".to_owned(),
                kind: "plan".to_owned(),
                tool_type: "plan".to_owned(),
                label: "Plan".to_owned(),
                detail: "Plan".to_owned(),
                danger: None,
                created_at: now_ms(),
            },
            tx,
            Some(json!({
                "plan": format!("Use sk-secret-12345678901234567890 and {huge}")
            })),
        );
    }

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    sync_office_core_to_ui(&app_state, &HashSet::new(), &mut ui);
    let card = ui
        .pending_perms
        .iter()
        .find(|p| p.id == "plan-secret")
        .expect("plan card synced");
    let plan_text = card
        .tool_input
        .as_ref()
        .and_then(|v| v.get("plan"))
        .and_then(Value::as_str)
        .expect("plan string");
    assert!(!plan_text.contains("sk-secret-12345678901234567890"));
    assert!(plan_text.ends_with('…'));
    assert!(
        plan_text.chars().count() <= station_core::redact::TOOL_INPUT_WIRE_MAX_STR_CHARS
    );

    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(bridge)
        .insert_resource(ui)
        .insert_resource(I18nStore::load_from_assets(&assets, "en"))
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::ApplySessionUndo {
            session_id: "s-busy".to_owned(),
            files: vec![target_file.to_string_lossy().into_owned()],
        });
    app.update();

    let undo = app
        .world()
        .resource::<UiState>()
        .session_undo
        .as_ref()
        .expect("undo state populated");
    assert_eq!(undo.error.as_deref(), Some("busy"));
    assert_eq!(std::fs::read_to_string(&target_file).unwrap(), "v2");
}

#[test]
fn remote_snapshot_parses_stuck_entries_and_accounts_preserves_renamed_main() {
    let snap_lock = Arc::new(Mutex::new(RemoteSnapshot::default()));
    apply_snapshot_to_remote(
        &snap_lock,
        &json!({
            "sessions": [],
            "perms": [{
                "id": "den-remote",
                "sess": "s1",
                "name": "claude",
                "kind": "denied",
                "type": "bash",
                "detail": "git push",
                "meta": { "reason": "blocked by policy" }
            }],
            "stuck": [{
                "id": "stuck:s1",
                "sess": "s1",
                "name": "claude",
                "kind": "repeat",
                "label": "cargo test",
                "n": 4,
                "mins": 3,
                "usd": 0.42
            }],
            "feed": []
        }),
    );
    let snap = snap_lock.lock().unwrap();
    let den = snap
        .pending_perms
        .iter()
        .find(|p| p.id == "den-remote")
        .expect("denied card parsed");
    assert_eq!(
        den.meta.as_ref().and_then(|m| m["reason"].as_str()),
        Some("blocked by policy")
    );
    let stuck = snap
        .pending_perms
        .iter()
        .find(|p| p.id == "stuck:s1")
        .expect("stuck card parsed");
    assert_eq!(stuck.kind, "stuck");
    assert_eq!(stuck.summary, "cargo test");
    assert_eq!(
        stuck.meta.as_ref().and_then(|m| m["stuck_n"].as_u64()),
        Some(4)
    );

    let accts = parse_accounts_from_view(&json!({
        "active": "",
        "accounts": [
            { "name": "", "label": "Work Personal", "active": true },
            { "name": "client-b", "label": "Client B", "active": false }
        ]
    }));
    assert_eq!(accts.len(), 2);
    assert_eq!(accts[0].slug, "");
    assert_eq!(accts[0].label, "Work Personal");
    assert!(accts[0].active);
    assert_eq!(accts[1].slug, "client-b");
    assert_eq!(accts[1].label, "Client B");
}

#[test]
fn bind_error_actions_emit_single_offline_toast_without_success_toast() {
    let dir = tempfile::tempdir().unwrap();
    let harnesses = Arc::new(HarnessService::new_win32(
        dir.path().to_path_buf(),
        PathBuf::from("agents-station.exe"),
        4310,
    ));
    let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let bridge = LiveServerBridge {
        backend: BridgeBackend::BindError {
            message: "offline".to_owned(),
            harnesses,
            harness_poller,
        },
        data_dir: dir.path().to_path_buf(),
        assets_dir: dir.path().to_path_buf(),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: false,
        banner_pushed: true,
        seen_perm_ids: HashSet::new(),
        dismissed_ci_ids: HashSet::new(),
        last_window_focused: None,
        feed_watermark_seeded: false,
        last_seen_feed_id: 0,
        last_remote_feed_sig: None,
        last_session_statuses: HashMap::new(),
        weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        toast_tx,
        toast_rx,
        async_tx,
        async_rx,
    };

    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(bridge)
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets, "en"))
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::DecidePlan {
            id: "p1".to_owned(),
            approve: true,
            feedback: String::new(),
        });
        ui.push_action(UiAction::StopSessionTask {
            session_id: "s1".to_owned(),
        });
    }
    app.update();

    let ui = app.world().resource::<UiState>();
    assert_eq!(
        ui.toasts.len(),
        2,
        "each offline action must emit exactly 1 offline toast, got {:?}",
        ui.toasts
    );
}

#[test]
fn task6_in_process_group_chat_whiteboard_wrapped_and_timelapse_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().to_path_buf();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    let bridge = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("InProcess state");

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(UiState::with_demo_seed(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    // 1. GroupChat: send message, create poll, send sticker, send photo, sync whiteboard, export wrapped, trigger timelapse
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SendGroupChat {
            text: "Hello @Claude".to_owned(),
            reply_to: None,
            sticker: None,
        });
        ui.push_action(UiAction::SendGroupChat {
            text: String::new(),
            reply_to: None,
            sticker: Some(3),
        });
        ui.push_action(UiAction::CreateGroupPoll {
            q: "Lunch?".to_owned(),
            opts: vec!["Pho".to_owned(), "Com tam".to_owned()],
        });
        ui.push_action(UiAction::SendGroupPhoto);
        ui.push_action(UiAction::SyncWhiteboardTodos(vec![
            TodoItem {
                id: "td-1".to_owned(),
                text: "Ship Wrapped PNG".to_owned(),
                done: false,
                done_at: 0,
            },
            TodoItem {
                id: "td-2".to_owned(),
                text: "Verify Timelapse GIF".to_owned(),
                done: true,
                done_at: 2,
            },
        ]));
        ui.push_action(UiAction::ExportWrappedPng {
            copy_clipboard: false,
        });
        ui.push_action(UiAction::TriggerTimelapseClip {
            shape: ClipShape::Square,
            music: true,
        });
    }
    app.update();

    let (text_id, poll_id) = {
        let office = state.office.lock().unwrap();
        let text_id = office
            .chat
            .msgs
            .iter()
            .find(|m| m.text == "Hello @Claude")
            .expect("text message persisted")
            .id
            .clone();
        let poll_id = office
            .chat
            .msgs
            .iter()
            .find(|m| m.kind == "poll")
            .expect("poll message persisted")
            .id
            .clone();
        assert!(
            office.chat.msgs.iter().any(|m| m.kind == "sticker" && m.sticker == Some(3)),
            "sticker message persisted"
        );
        assert!(
            office.chat.msgs.iter().any(|m| m.kind == "photo" && m.photo.is_some()),
            "photo message persisted"
        );
        assert_eq!(office.todos.len(), 2, "SyncWhiteboardTodos updates office.todos");
        (text_id, poll_id)
    };

    // 2. React, vote poll, reply, and recall own message
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::ReactGroupChat {
            id: text_id.clone(),
            emoji: "❤️".to_owned(),
        });
        ui.push_action(UiAction::VoteGroupPoll {
            id: poll_id.clone(),
            option_index: 1,
        });
        ui.push_action(UiAction::SendGroupChat {
            text: "Replying now".to_owned(),
            reply_to: Some(text_id.clone()),
            sticker: None,
        });
        ui.push_action(UiAction::RecallGroupChat {
            id: text_id.clone(),
        });
    }
    app.update();

    {
        let office = state.office.lock().unwrap();
        assert!(
            office.chat.by_id(&text_id).expect("msg").recalled,
            "RecallGroupChat must recall own message"
        );
        let poll_msg = office.chat.by_id(&poll_id).expect("poll");
        assert_eq!(
            poll_msg.poll.as_ref().unwrap().opts[1].by,
            vec!["me".to_owned()],
            "VoteGroupPoll must record vote on option 1"
        );
        assert!(
            office
                .chat
                .msgs
                .iter()
                .any(|m| m.text == "Replying now"
                    && m.reply.as_ref().is_some_and(|r| r.id == text_id)),
            "Reply message must preserve reply_ref"
        );
    }

    // 3. Verify 1080x1350 Wrapped PNG (exported off-thread) + Timelapse GIF + procedural lo-fi WAV on disk
    let shots_dir = data_dir.join("shots");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut wrapped_png = None;
    while std::time::Instant::now() < deadline {
        if let Ok(rd) = std::fs::read_dir(&shots_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with("wrapped-") && n.ends_with(".png"))
                    && p.metadata().is_ok_and(|m| m.len() > 100)
                {
                    wrapped_png = Some(p);
                    break;
                }
            }
        }
        if wrapped_png.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let wrapped_png = wrapped_png.expect("wrapped PNG must be written to data/shots/");
    let wrapped_bytes = std::fs::read(&wrapped_png).unwrap();
    assert!(wrapped_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let img = image::load_from_memory(&wrapped_bytes).unwrap();
    assert_eq!((img.width(), img.height()), (1080, 1350));

    let files: Vec<PathBuf> = std::fs::read_dir(&shots_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    #[cfg(windows)]
    {
        let mp4_file = files
            .iter()
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("mp4"))
            .expect("timelapse MP4 must be written to data/shots/");
        let mp4_bytes = std::fs::read(mp4_file).unwrap();
        assert!(mp4_bytes.len() > 4096);
        assert_eq!(&mp4_bytes[4..8], b"ftyp");
        assert!(mp4_bytes.windows(4).any(|w| w == b"moov"));
        assert!(mp4_bytes.windows(4).any(|w| w == b"avc1"));
        assert!(mp4_bytes.windows(4).any(|w| w == b"mp4a"));
    }
    #[cfg(not(windows))]
    {
        let gif_file = files
            .iter()
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("gif"))
            .expect("timelapse GIF must be written to data/shots/");
        let gif_bytes = std::fs::read(gif_file).unwrap();
        assert!(gif_bytes.starts_with(b"GIF89a") || gif_bytes.starts_with(b"GIF87a"));

        let wav_file = files
            .iter()
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("wav"))
            .expect("timelapse lo-fi WAV must be written to data/shots/");
        let wav_bytes = std::fs::read(wav_file).unwrap();
        assert_eq!(&wav_bytes[0..4], b"RIFF");
        assert_eq!(&wav_bytes[8..12], b"WAVE");
    }
}

#[test]
fn task6_review_guards_bound_image_decode_sanitize_wrapped_date_and_redact_todos() {
    // 1. Oversized / invalid image bytes fail safely
    let oversized = vec![0u8; MAX_CHAT_IMAGE_BYTES + 1];
    assert!(decode_bounded_chat_preview("big".to_owned(), &oversized).is_err());
    assert!(decode_bounded_chat_preview("bad".to_owned(), b"not-an-image").is_err());
    assert!(decode_chat_data_url("bad".to_owned(), "data:text/html;base64,PGI+").is_err());

    // 2. Valid data-URL photo generated by render_group_chat_photo_data_url decodes cleanly
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let i18n = I18nStore::load_from_assets(&assets_dir, "en");
    let mut ui_demo = UiState::with_demo_seed(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui_demo.streamer_mode = true;
    let data_url = render_group_chat_photo_data_url(&ui_demo, &i18n, None, &assets_dir)
        .expect("valid JPEG data URL");
    assert!(data_url.starts_with("data:image/jpeg;base64,"));
    let prev = decode_chat_data_url("photo-1".to_owned(), &data_url)
        .expect("data URL must decode cleanly through bounded decoder");
    assert!(prev.width > 0 && prev.width <= 360);
    assert!(prev.height > 0 && prev.height <= 270);

    // 3. Wrapped filename date tag sanitization blocks traversal
    assert_eq!(sanitize_wrapped_date_tag("2026-11-26"), "2026-11-26");
    assert_eq!(sanitize_wrapped_date_tag("../../etc/passwd"), "etcpasswd");
    assert_eq!(sanitize_wrapped_date_tag("///..."), "latest");
    assert_eq!(sanitize_wrapped_date_tag(""), "latest");
}

#[test]
fn task6_attached_http_persists_chat_poll_todos_and_fetches_wrapped() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().to_path_buf();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let daemon = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        false,
    );
    let daemon_state = daemon.in_process_state().expect("daemon InProcess");

    let attached = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        true,
    );
    assert_eq!(attached.mode(), BridgeMode::AttachedHttp);

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(attached)
        .add_event::<AppExit>()
        .add_systems(Update, (sync_live_state_to_ui, process_ui_actions).chain());

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::CreateGroupPoll {
            q: "Attached poll?".to_owned(),
            opts: vec!["Yes".to_owned(), "No".to_owned()],
        });
        ui.push_action(UiAction::SyncWhiteboardTodos(vec![TodoItem {
            id: "td-http-1".to_owned(),
            text: "Sync over HTTP".to_owned(),
            done: false,
            done_at: 0,
        }]));
        ui.push_action(UiAction::FetchWrapped);
    }
    app.update();

    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let mut all_synced = false;
    while std::time::Instant::now() < deadline {
        app.update();
        let (poll_ok, todo_ok) = {
            let office = daemon_state.office.lock().unwrap();
            let p = office
                .chat
                .msgs
                .iter()
                .any(|m| m.kind == "poll" && m.text.contains("Attached poll?"));
            let t = office
                .todos
                .iter()
                .any(|v| v.get("text").and_then(Value::as_str) == Some("Sync over HTTP"));
            (p, t)
        };
        let wrapped_ok = app.world().resource::<UiState>().wrapped.loaded;
        if poll_ok && todo_ok && wrapped_ok {
            all_synced = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        all_synced,
        "AttachedHttp must persist poll (/api/chat), todos (/api/todos), and load /api/wrapped"
    );
    drop(daemon);
}

#[test]
fn task7_attached_http_fetches_burn_vault_accounts_phone_and_updates_pin() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().to_path_buf();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let daemon = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        false,
    );
    let daemon_state = daemon.in_process_state().expect("daemon InProcess");
    let old_pin = daemon_state.auth.current_pin();

    let attached = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        true,
    );
    assert_eq!(attached.mode(), BridgeMode::AttachedHttp);

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(attached)
        .add_event::<AppExit>()
        .add_systems(Update, (sync_live_state_to_ui, process_ui_actions).chain());

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::FetchBurn(BurnRange::Days30));
        ui.push_action(UiAction::FetchVaultList {
            query: String::new(),
            fresh: false,
            seq: 1,
        });
        ui.push_action(UiAction::FetchVaultReport);
        ui.push_action(UiAction::FetchAiAccounts);
        ui.push_action(UiAction::FetchPhoneStatus);
        ui.push_action(UiAction::ToggleLan(true));
        ui.push_action(UiAction::TogglePhoneApprove(true));
        ui.push_action(UiAction::SetSysAutoClose(4));
        ui.push_action(UiAction::UpdatePin { pin: None });
        ui.push_action(UiAction::TestWebPush);
    }
    app.update();

    let expected_push_none = app
        .world()
        .resource::<I18nStore>()
        .tr("topbar.phone.pushNone");
    let deadline = std::time::Instant::now() + Duration::from_secs(6);
    let mut all_ok = false;
    while std::time::Instant::now() < deadline {
        app.update();
        let ui = app.world().resource::<UiState>();
        let burn_ok = ui.burn_drawer.loaded_range == Some(BurnRange::Days30);
        let vault_ok = ui.vault_drawer.loaded && ui.vault_drawer.report.loaded;
        let accts_ok = ui.ai_accounts.loaded;
        let phone_ok = ui.phone_modal.loaded
            && ui.phone_modal.lan_on
            && ui.phone_modal.phone_approve
            && ui.pairing_pin.len() == 6
            && ui.pairing_pin != old_pin;
        let push_none_ok = ui.toasts.iter().any(|t| t.body == expected_push_none);
        let auto_ok = daemon_state.prefs.lock().unwrap().auto_close() == 4;
        if burn_ok && vault_ok && accts_ok && phone_ok && push_none_ok && auto_ok {
            all_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        all_ok,
        "AttachedHttp must load Burn 30d, Vault + Report, AI Accounts, Phone status, LAN/Approve/AutoClose, toast pushNone when sent==0, and regenerate PIN"
    );

    // Regression check (#3): next sync tick applying RemoteSnapshot MUST NOT overwrite the new PIN back to old_pin.
    let new_pin = app.world().resource::<UiState>().pairing_pin.clone();
    {
        let snap_clone = match &app.world().resource::<LiveServerBridge>().backend {
            BridgeBackend::AttachedHttp { snapshot, .. } => {
                snapshot.lock().unwrap().clone()
            }
            _ => panic!("expected AttachedHttp"),
        };
        let mut ui = app.world_mut().resource_mut::<UiState>();
        apply_remote_snapshot_to_ui(&snap_clone, &mut ui);
        assert_eq!(
            ui.pairing_pin, new_pin,
            "RemoteSnapshot must carry the updated PIN so sync_timer never reverts it"
        );
    }
    drop(daemon);
}

#[test]
fn parse_ai_slots_parses_windows_and_rows_and_localizes_error_codes() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let payload = json!({
        "auto": true,
        "accounts": [
            {
                "name": "",
                "label": "Main",
                "active": true,
                "windows": [
                    { "key": "session", "label": "5h", "pct": 42.5, "resetsAt": 1700000000000u64 },
                    { "key": "weekly", "label": "7d", "pct": 78.0, "resetsAt": 1700500000000u64 }
                ]
            }
        ],
        "codex": {
            "auto": false,
            "accounts": [
                {
                    "slug": "cx1",
                    "label": "Codex",
                    "active": true,
                    "rows": [{ "key": "session", "label": "5h", "used": 61.0 }]
                }
            ]
        },
        "ag": {
            "auto": true,
            "away": true,
            "pending": "ag-2",
            "accounts": [
                {
                    "slug": "ag-1",
                    "label": "AG",
                    "active": true,
                    "windows": [{ "key": "model", "label": "Claude", "pct": 88.0 }]
                }
            ]
        }
    });
    let parsed = parse_ai_accounts_from_json(&payload);
    match parsed {
        BridgeAsyncResult::AiAccountsData { claude, codex, ag, ag_away, ag_pending, .. } => {
            assert_eq!(claude[0].windows.len(), 2);
            assert_eq!(claude[0].windows[0].key, "session");
            assert!((claude[0].windows[0].pct - 42.5).abs() < 0.01);
            assert_eq!(codex[0].windows.len(), 1);
            assert!((codex[0].windows[0].pct - 61.0).abs() < 0.01);
            assert_eq!(ag[0].windows.len(), 1);
            assert!(ag_away);
            assert_eq!(ag_pending.as_deref(), Some("ag-2"));
        }
        _ => panic!("expected AiAccountsData"),
    }

    for lang in ["en", "vi", "th"] {
        let tr = I18nStore::load_from_assets(&assets_dir, lang);
        for code in ["noCopy", "inSeat", "badName", "noAccount", "noDb"] {
            let resolved = resolve_ai_error_code(&tr, code);
            assert!(
                resolved.is_some(),
                "account error code '{code}' must resolve in locale '{lang}'"
            );
        }
    }
}

#[test]
fn task7_all_i18n_keys_resolve_cleanly_in_en_vi_th() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let keys = [
        // Bridge handlers
        "burn.title",
        "burn.unreachable",
        "vault.title",
        "vault.tabReport",
        "vault.gotIt",
        "drawer.unreachable",
        "drawer.copyFailed",
        "ui.macDrawer.title",
        "mac.action.done",
        "mac.action.failed",
        "mac.action.unreachable",
        "mac.auto.label",
        "mac.auto.savedOff",
        "mac.auto.saved",
        "mac.auto.hours",
        "mac.stranded.title",
        "mac.stranded.open",
        "mac.stranded.gone",
        "ai.title",
        "ai.failed",
        "ai.ag.pending",
        "ai.ag.cancelPending",
        "ai.ag.awayOk",
        "ui.phoneModal.title",
        "topbar.phone.isOn",
        "topbar.phone.isOff",
        "topbar.phone.tabAway",
        "topbar.phone.tunStarting",
        "topbar.phone.fixedTitle",
        "topbar.phone.approve",
        "topbar.phone.pinTitle",
        "topbar.phone.pinSaved",
        "topbar.phone.notifySent",
        "topbar.phone.pushNone",
        "server.push.testTitle",
        "server.push.testBody",
        // Newly added station.* keys for Task 7
        "station.burn30d",
        "station.privateWs",
        "station.addAppTitle",
        "station.addAppDesc",
        "station.addAppId",
        "station.addAppLabel",
        "station.addAppPath",
        "station.addAppSave",
        "station.addAppAdded",
        "station.customApps",
        "station.remove",
        "station.saveSeat",
        "station.moveUp",
        "station.moveDown",
        "station.emailLabel",
        "station.accountsOpen",
        "station.pinWeak",
        "station.kb",
        "station.cpu",
        "station.loadEarlier",
        "station.streamerRedacted",
    ];
    for lang in ["en", "vi", "th"] {
        let tr = I18nStore::load_from_assets(&assets_dir, lang);
        for key in keys {
            let val = tr.tr(key);
            assert_ne!(
                val, key,
                "i18n key '{key}' failed to resolve in locale '{lang}'"
            );
            assert!(
                !val.trim().is_empty(),
                "i18n key '{key}' resolved to empty string in locale '{lang}'"
            );
        }
    }
}

#[test]
fn sync_live_sessions_to_3d_writes_clamped_cpu_load_into_server_rack_telemetry() {
    let mut app = App::new();
    let mut ui = UiState::default();
    ui.sys.cpu_pct = 64.0;
    app.insert_resource(ui);
    app.insert_resource(station_3d::ServerRackTelemetry::default());
    app.add_systems(Update, sync_live_sessions_to_3d);

    app.update();
    let load = app.world().resource::<station_3d::ServerRackTelemetry>().cpu_load;
    assert!(
        (load - 0.64).abs() < 1e-4,
        "expected cpu_load 0.64 from ui.sys.cpu_pct=64.0, got {load}"
    );

    app.world_mut().resource_mut::<UiState>().sys.cpu_pct = 145.0;
    app.update();
    assert_eq!(
        app.world().resource::<station_3d::ServerRackTelemetry>().cpu_load,
        1.0,
        "cpu_load must clamp to 1.0 above 100%"
    );

    app.world_mut().resource_mut::<UiState>().sys.cpu_pct = -5.0;
    app.update();
    assert_eq!(
        app.world().resource::<station_3d::ServerRackTelemetry>().cpu_load,
        0.0,
        "cpu_load must clamp to 0.0 below 0%"
    );
}

#[test]
fn sync_live_sessions_to_3d_populates_props_live_telemetry_for_cups_stacks_and_dev_servers() {
    let mut app = App::new();
    let mut ui = UiState::default();
    ui.sessions.push(SessionCard {
        id: "sess-props-1".into(),
        agent: "claude".into(),
        project: "agents-station".into(),
        dir: r"D:\mystation\agents-station".into(),
        status: "rest".into(),
        desk: 2,
        ctx_pct: 0.91,
        cache_warmth: CacheWarmth::Warm(4),
        ..Default::default()
    });
    ui.mac_drawer.dev_servers.push(DevServerUi {
        pid: 4242,
        start: 0,
        label: "vite".into(),
        ports: vec![5173],
        dir: r"d:\mystation\agents-station".into(),
        up_sec: 120,
        cpu: 28,
        mem_bytes: 0,
        conns: 1,
        idle_sec: 0,
    });
    ui.mac_drawer.dev_servers.push(DevServerUi {
        pid: 9001,
        start: 0,
        label: "orphan-api".into(),
        ports: vec![8080],
        dir: r"d:\other\closed-repo".into(),
        up_sec: 500,
        cpu: 5,
        mem_bytes: 0,
        conns: 0,
        idle_sec: 300,
    });
    app.insert_resource(ui);
    app.insert_resource(station_3d::PropsLiveTelemetry::default());
    app.add_systems(Update, sync_live_sessions_to_3d);

    app.update();
    let tel = app.world().resource::<station_3d::PropsLiveTelemetry>();
    assert!(tel.live_synced);
    assert_eq!(tel.desks.len(), 1);
    assert_eq!(tel.desks[0].desk_index, 2);
    assert!(tel.desks[0].resting);
    assert!((tel.desks[0].ctx_pct - 0.91).abs() < 1e-4);
    assert!((tel.desks[0].cache_warmth - 0.8).abs() < 1e-4);
    assert_eq!(tel.dev_servers.len(), 2);
    assert!(tel.dev_servers[0].alive);
    assert_eq!(tel.dev_servers[0].desk_index, Some(2));
    assert_eq!(tel.dev_servers[0].port, Some(5173));
    assert!(!tel.dev_servers[1].alive);
    assert_eq!(tel.dev_servers[1].desk_index, None);
}

#[test]
fn bridge_live_demo_replay_weather_trophies_and_photostrips_sync_cleanly() {
    // 1. Weather sync applies Open-Meteo code & temp to OfficeLifeState and UiState
    let mut life = station_3d::life::OfficeLifeState::default();
    let mut ui = UiState::default();
    apply_weather_to_state(95, 25.4, &mut life, &mut ui);
    assert!(life.storm);
    assert_eq!(life.rain_intensity, 1.0);
    assert_eq!(ui.weather_temp_c, 25);
    assert!(!ui.weather_desc.is_empty());

    // 2. Live Demo emitter drives ui.sessions, ui.feed, Postbox, TestsBoard, Incidents
    let mut app = App::new();
    let mut demo_ui = UiState::default();
    demo_ui.demo_running = true;
    let mut demo_sim = station_3d::DemoSimState::default();
    demo_sim.start();
    app.insert_resource(Time::<()>::default())
        .insert_resource(demo_ui)
        .insert_resource(demo_sim)
        .insert_resource(station_3d::PostboxState::default())
        .insert_resource(station_3d::IncidentState::default())
        .insert_resource(station_3d::TestsBoardState::default())
        .insert_resource(station_3d::RocketLaunchQueue::default())
        .insert_resource(station_3d::CastEvents::default())
        .add_systems(Update, step_demo_simulation_system);

    for _ in 0..210 {
        app.world_mut()
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_millis(250));
        app.update();
    }
    assert_eq!(app.world().resource::<UiState>().sessions.len(), 6);
    assert!(!app.world().resource::<UiState>().feed.is_empty());
    assert!(app.world().resource::<station_3d::IncidentState>().is_active());
    assert!(app.world().resource::<station_3d::PostboxState>().today_commits >= 1);

    // 3. Replay world snapshot projects sessions & feed at scrubbed cursor
    let mut rep = station_3d::replay::ReplayState::default();
    rep.load_events(vec![
        station_3d::replay::ReplayEvent {
            ts: 10_000,
            session_id: "r1".into(),
            kind: "ev".into(),
            summary: "Edited bridge.rs".into(),
            agent: "claude".into(),
            project: "agents-station".into(),
            status: "work".into(),
            tool: "edit".into(),
            desk: Some(1),
            event_type: "edit".into(),
        },
        station_3d::replay::ReplayEvent {
            ts: 20_000,
            session_id: "r1".into(),
            kind: "ev".into(),
            summary: "Turn finished".into(),
            agent: "claude".into(),
            project: "agents-station".into(),
            status: "rest".into(),
            tool: "stop".into(),
            desk: Some(1),
            event_type: "stop".into(),
        },
    ]);
    rep.scrub(0.0);
    let mut rep_ui = UiState::default();
    apply_replay_snapshot_to_ui(&rep, &mut rep_ui);
    assert_eq!(rep_ui.sessions.len(), 1);
    assert_eq!(rep_ui.sessions[0].status, "work");
    assert_eq!(rep_ui.feed.len(), 1);

    rep.scrub(1.0);
    apply_replay_snapshot_to_ui(&rep, &mut rep_ui);
    assert_eq!(rep_ui.sessions[0].status, "rest");
    assert_eq!(rep_ui.feed.len(), 2);

    // 4. Trophies (totals.json) & Photostrips (shots/) sync via sync_life_world_data_system
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("totals.json"),
        r#"{"since":1700000000000,"live":{"prompts":200},"earned":{"open":1700000000000,"p100":1}}"#,
    )
    .unwrap();
    let shots = tmp.path().join("shots");
    std::fs::create_dir_all(&shots).unwrap();
    image::RgbaImage::from_pixel(64, 96, image::Rgba([90, 140, 220, 255]))
        .save(shots.join("s1.png"))
        .unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
        "127.0.0.1".into(),
        0,
        false,
        false,
    );
    let mut sync_app = App::new();
    sync_app
        .insert_resource(Time::<()>::default())
        .insert_resource(bridge)
        .insert_resource(station_3d::TrophiesShelfState::default())
        .insert_resource(station_3d::PhotostripsState::default())
        .add_systems(Update, sync_life_world_data_system);
    sync_app.update();
    assert_eq!(sync_app.world().resource::<station_3d::TrophiesShelfState>().entries.len(), 1);
    assert_eq!(sync_app.world().resource::<station_3d::PhotostripsState>().loaded_paths.len(), 1);
}

#[test]
fn demo_replay_isolation_replay_incident_effects_and_demo_off_reset() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    // 1. step_demo_simulation_system MUST early-return while ui.replay_active is true
    let mut demo_app = App::new();
    let mut ui = UiState::default();
    ui.demo_running = true;
    ui.replay_active = true;
    let mut demo_sim = station_3d::DemoSimState::default();
    demo_sim.start();
    let initial_sim_secs = demo_sim.sim_secs;
    demo_app
        .insert_resource(Time::<()>::default())
        .insert_resource(ui)
        .insert_resource(demo_sim)
        .insert_resource(station_3d::PostboxState::default())
        .insert_resource(station_3d::IncidentState::default())
        .insert_resource(station_3d::TestsBoardState::default())
        .insert_resource(station_3d::RocketLaunchQueue::default())
        .insert_resource(station_3d::CastEvents::default())
        .add_systems(Update, step_demo_simulation_system);
    for _ in 0..8 {
        demo_app
            .world_mut()
            .resource_mut::<Time<()>>()
            .advance_by(Duration::from_millis(250));
        demo_app.update();
    }
    assert_eq!(
        demo_app.world().resource::<station_3d::DemoSimState>().sim_secs,
        initial_sim_secs,
        "step_demo_simulation_system must early-return when ui.replay_active is true"
    );
    assert!(
        demo_app.world().resource::<UiState>().feed.is_empty(),
        "demo must not overwrite replay feed while replay is active"
    );

    // 2. Replay incident_active projects onto OfficeLifeState & IncidentState, and ReplayClose clears needs_live_restore
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".into(),
        0,
        false,
        false,
    );
    let mut rep = station_3d::replay::ReplayState::default();
    rep.load_events(vec![
        station_3d::replay::ReplayEvent {
            ts: 10_000,
            session_id: "s1".into(),
            kind: "ev".into(),
            summary: "f1".into(),
            agent: "claude".into(),
            project: "api".into(),
            status: "work".into(),
            tool: "bash".into(),
            desk: Some(0),
            event_type: "fail".into(),
        },
        station_3d::replay::ReplayEvent {
            ts: 11_000,
            session_id: "s1".into(),
            kind: "ev".into(),
            summary: "f2".into(),
            agent: "claude".into(),
            project: "api".into(),
            status: "work".into(),
            tool: "bash".into(),
            desk: Some(0),
            event_type: "fail".into(),
        },
        station_3d::replay::ReplayEvent {
            ts: 12_000,
            session_id: "s1".into(),
            kind: "ev".into(),
            summary: "f3".into(),
            agent: "claude".into(),
            project: "api".into(),
            status: "work".into(),
            tool: "bash".into(),
            desk: Some(0),
            event_type: "fail".into(),
        },
    ]);
    rep.scrub(1.0);
    assert!(rep.snapshot.incident_active);

    let mut act_app = App::new();
    let mut act_ui = UiState::default();
    act_ui.demo_running = true;
    act_ui.replay_active = true;
    act_ui.push_action(UiAction::ReplayScrub(1.0));
    let mut pb = station_3d::PostboxState::default();
    pb.on_commit();
    let inc = station_3d::IncidentState::default();
    let mut tb = station_3d::TestsBoardState::default();
    tb.set_row(0, station_3d::TestRunStatus::Fail);

    act_app
        .insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(bridge)
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(act_ui)
        .insert_resource(rep)
        .insert_resource(station_3d::DemoSimState::default())
        .insert_resource(station_3d::life::OfficeLifeState::default())
        .insert_resource(pb)
        .insert_resource(inc)
        .insert_resource(tb)
        .add_systems(Update, (process_ui_actions, step_replay_system).chain());
    act_app.update();

    assert!(
        act_app
            .world()
            .resource::<station_3d::life::OfficeLifeState>()
            .incident_active,
        "Replay scrub onto 3-fail incident must set OfficeLifeState.incident_active"
    );
    assert!(
        act_app.world().resource::<station_3d::IncidentState>().is_active(),
        "Replay scrub onto 3-fail incident must activate IncidentState"
    );

    // Close replay -> clears needs_live_restore and clears replay incident
    act_app
        .world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::ReplayClose);
    act_app.update();
    assert!(
        !act_app
            .world()
            .resource::<station_3d::replay::ReplayState>()
            .needs_live_restore,
        "ReplayClose must clear rep.needs_live_restore after restoring live state"
    );
    assert!(
        !act_app
            .world()
            .resource::<station_3d::life::OfficeLifeState>()
            .incident_active,
        "ReplayClose must clear replay-projected incident_active"
    );

    // 3. ToggleDemo OFF must reset PostboxState, IncidentState, TestsBoardState cleanly
    {
        let mut inc_res = act_app.world_mut().resource_mut::<station_3d::IncidentState>();
        inc_res.record_failure();
        inc_res.record_failure();
        inc_res.record_failure();
        assert!(inc_res.is_active());
    }
    act_app
        .world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::ToggleDemo);
    act_app.update();
    assert!(!act_app.world().resource::<UiState>().demo_running);
    assert_eq!(
        act_app.world().resource::<station_3d::PostboxState>().in_box,
        0,
        "ToggleDemo OFF must reset PostboxState"
    );
    assert!(
        !act_app.world().resource::<station_3d::IncidentState>().is_active(),
        "ToggleDemo OFF must reset IncidentState"
    );
    assert_eq!(
        act_app.world().resource::<station_3d::TestsBoardState>().rows[0].status,
        station_3d::TestRunStatus::Idle,
        "ToggleDemo OFF must reset TestsBoardState"
    );
}

#[test]
fn live_feed_watermark_and_quota_and_your_turn_sync_without_duplication() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir,
        "127.0.0.1".into(),
        0,
        false,
        false,
    );
    let app_state = match &bridge.backend {
        BridgeBackend::InProcess { app_state, .. } => app_state.clone(),
        _ => panic!("expected InProcess backend"),
    };

    // Seed one working session + real feed events (commit, push, testok, 3x fail)
    {
        let mut office = app_state.office.lock().unwrap();
        office.ingest_raw_event(json!({
            "hook_event_name": "SessionStart",
            "session_id": "sess-1",
            "cwd": "d:/work/my-api"
        }));
        let s = office.sessions.get_mut("sess-1").expect("session registered");
        s.desk = 2;
        s.status = "work".to_owned();
        for (id, kind, label) in [
            (101u64, "commit", "git commit -m feat"),
            (102, "push", "git push origin main"),
            (103, "testok", "cargo test passed"),
            (104, "fail", "build failed 1"),
            (105, "fail", "build failed 2"),
            (106, "fail", "build failed 3"),
        ] {
            office.feed.push_back(station_core::state::sessions::FeedItem {
                id,
                ts: now_ms(),
                sess: "sess-1".to_owned(),
                name: "my-api".to_owned(),
                kind: kind.to_owned(),
                label: label.to_owned(),
                desc: None,
                image: None,
            });
        }
    }

    let mut ui = UiState::default();
    ui.ai_accounts.claude.push(AiAccountEntry {
        slug: "main".into(),
        label: "Main".into(),
        email: "dev@example.com".into(),
        plan: "max".into(),
        active: true,
        has_credentials: true,
        note: String::new(),
        windows: vec![QuotaWindowUi {
            key: "session".into(),
            label: "5h".into(),
            pct: 100.0,
            resets_at_ms: now_ms() + 600_000,
        }],
    });

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(bridge)
        .insert_resource(ui)
        .insert_resource(station_3d::life::OfficeLifeState::default())
        .insert_resource(station_3d::PostboxState::default())
        .insert_resource(station_3d::IncidentState::default())
        .insert_resource(station_3d::TestsBoardState::default())
        .insert_resource(station_3d::QuotaBoardState::default())
        .insert_resource(station_3d::YourTurnState::default())
        .insert_resource(station_3d::RocketLaunchQueue::default())
        .add_systems(Update, sync_live_state_to_ui);

    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(1100));
    app.update();

    assert_eq!(
        app.world().resource::<station_3d::PostboxState>().today_commits,
        1,
        "real live commit feed item must increment PostboxState"
    );
    assert!(
        app.world().resource::<station_3d::PostboxState>().push_due_secs > 0.0,
        "real live push feed item must trigger postman"
    );
    assert_eq!(
        app.world().resource::<station_3d::TestsBoardState>().rows[2].status,
        station_3d::TestRunStatus::Pass,
        "real live testok feed item must light TestsBoardState row"
    );
    assert!(
        app.world().resource::<station_3d::IncidentState>().is_active(),
        "3 real live fail feed items must activate IncidentState"
    );
    assert!(
        app.world().resource::<station_3d::QuotaBoardState>().exhausted,
        "100% active account quota must fold out QuotaBoardState"
    );

    // Second tick with unchanged feed must NOT duplicate commit count
    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(1100));
    app.update();
    assert_eq!(
        app.world().resource::<station_3d::PostboxState>().today_commits,
        1,
        "watermark must prevent re-processing already-seen feed items"
    );

    // Transition session from work -> rest while unfocused -> YourTurnState records unseen_done
    {
        let mut office = app_state.office.lock().unwrap();
        if let Some(s) = office.sessions.get_mut("sess-1") {
            s.status = "rest".to_owned();
        }
    }
    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(1100));
    app.update();
    assert!(
        app.world()
            .resource::<station_3d::YourTurnState>()
            .unseen_done
            .iter()
            .any(|id| id == "sess-1"),
        "work -> rest transition while unfocused must register in YourTurnState"
    );
}

#[test]
fn world_rebuild_resyncs_photostrips_and_trophies_immediately_while_offline_skips_clock_and_weather() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    std::fs::write(
        tmp.path().join("totals.json"),
        r#"{"since":1700000000000,"live":{"prompts":200},"earned":{"open":1700000000000,"p100":1}}"#,
    )
    .unwrap();
    let shots = tmp.path().join("shots");
    std::fs::create_dir_all(&shots).unwrap();
    image::RgbaImage::from_pixel(64, 96, image::Rgba([90, 140, 220, 255]))
        .save(shots.join("s1.png"))
        .unwrap();

    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".into(),
        0,
        false,
        false,
    );
    let mut app = App::new();
    let mut clock = station_3d::CastClock::default();
    clock.minutes = 42;
    app.insert_resource(Time::<()>::default())
        .insert_resource(bridge)
        .insert_resource(UiState::default())
        .insert_resource(Assets::<Mesh>::default())
        .insert_resource(Assets::<StandardMaterial>::default())
        .insert_resource(Assets::<Image>::default())
        .insert_resource(station_3d::TrophiesShelfState::default())
        .insert_resource(station_3d::PhotostripsState::default())
        .insert_resource(clock)
        .insert_resource(station_3d::StaffCastState::default())
        .insert_resource(station_3d::AltarState::default())
        .insert_resource(station_3d::life::OfficeLifeState::default())
        .add_systems(Update, sync_life_world_data_system);

    // First tick (no palette yet) initializes timer
    app.update();
    assert_eq!(app.world().resource::<station_3d::CastClock>().minutes, 42);
    assert!(
        !app.world()
            .resource::<LiveServerBridge>()
            .weather_fetch_in_flight
            .load(std::sync::atomic::Ordering::Acquire),
        "offline test bridge must never trigger Open-Meteo fetch"
    );

    // Simulate world rebuild: insert brand-new WorldPalette + PhotostripSlot and tick only 0.1s (< 5s)
    let mat_h = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial::default());
    let slot_ent = app
        .world_mut()
        .spawn((
            station_3d::PhotostripSlot {
                index: 0,
                mat: mat_h.clone(),
            },
            Visibility::Hidden,
        ))
        .id();
    let pal = app.world_mut().resource_scope(|_w, mut meshes: Mut<Assets<Mesh>>| {
        WorldPalette::new(&mut meshes)
    });
    app.world_mut().insert_resource(pal);
    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(100));
    app.update();

    assert_eq!(
        *app.world().get::<Visibility>(slot_ent).unwrap(),
        Visibility::Visible,
        "newly added WorldPalette (world rebuild) must resync photostrips immediately without waiting 5s"
    );
    assert!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&mat_h)
            .unwrap()
            .base_color_texture
            .is_some(),
        "photostrip slot material must receive uploaded texture immediately after rebuild"
    );

    // Wall-clock sync helper computes exact weekday, last-weekday-of-month, Vietnamese workday & altar date
    let mut c = station_3d::CastClock::default();
    let mut st = station_3d::StaffCastState::default();
    let mut al = station_3d::AltarState::default();
    let dt_last_wd = chrono::NaiveDate::from_ymd_opt(2026, 1, 30)
        .unwrap()
        .and_hms_opt(14, 35, 0)
        .unwrap();
    sync_wall_clock_to_cast_and_altar(dt_last_wd, Some(&mut c), Some(&mut st), Some(&mut al));
    assert_eq!(c.minutes, 14 * 60 + 35);
    assert_eq!(c.weekday, 5); // Friday
    assert_eq!(c.day_of_month, 30);
    assert!(c.is_last_weekday_of_month, "2026-01-30 (Fri) is last weekday of Jan 2026");
    assert!(c.is_workday);
    assert_eq!(st.clock_minutes, 14 * 60 + 35);
    assert_eq!(al.date_ymd, (2026, 1, 30));

    // 2026-01-02 is Vietnamese SwapOff -> is_workday == false
    let dt_swap_off = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
        .unwrap()
        .and_hms_opt(9, 15, 0)
        .unwrap();
    sync_wall_clock_to_cast_and_altar(dt_swap_off, Some(&mut c), None, None);
    assert!(!c.is_workday);
    assert!(!c.is_last_weekday_of_month);

    // 2026-01-10 is Vietnamese MakeupSaturday -> is_workday == true
    let dt_makeup = chrono::NaiveDate::from_ymd_opt(2026, 1, 10)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap();
    sync_wall_clock_to_cast_and_altar(dt_makeup, Some(&mut c), None, None);
    assert!(c.is_workday);

    // Open-Meteo in-flight AtomicBool guard suppresses duplicate concurrent fetches
    let (tx, _rx) = mpsc::channel(4);
    let in_flight = Arc::new(std::sync::atomic::AtomicBool::new(true));
    assert!(
        !spawn_open_meteo_fetch("hcm".to_owned(), tx, in_flight.clone(), None),
        "in-flight guard must suppress duplicate concurrent weather fetch"
    );
    // RAII guard resets flag cleanly on drop
    {
        let _g = WeatherInFlightGuard(in_flight.clone());
    }
    assert!(!in_flight.load(std::sync::atomic::Ordering::Acquire));
}

#[test]
fn lite_to_3d_switch_falls_back_to_standalone_spawn_or_reverts_cleanly() {
    let mut ui = UiState::default();
    ui.view_mode = ViewMode::Mode3D;

    // 1. TrayDaemon parent handles switch -> exits immediately without standalone spawn.
    let mut spawned = false;
    assert!(switch_lite_process_to_3d_with(
        4310,
        &mut ui,
        || true,
        |_| {
            spawned = true;
            Ok(())
        },
    ));
    assert!(!spawned);

    // 2. Standalone --panel/--lite (no TrayDaemon) -> spawns full 3D process on active port.
    let mut spawned_port = 0u16;
    assert!(switch_lite_process_to_3d_with(
        4399,
        &mut ui,
        || false,
        |p| {
            spawned_port = p;
            Ok(())
        },
    ));
    assert_eq!(spawned_port, 4399);

    // 3. If standalone spawn also fails -> reverts to ViewMode::Lite2D and pushes error toast.
    ui.view_mode = ViewMode::Mode3D;
    ui.toasts.clear();
    assert!(!switch_lite_process_to_3d_with(
        4310,
        &mut ui,
        || false,
        |_| Err("missing binary".to_owned()),
    ));
    assert_eq!(ui.view_mode, ViewMode::Lite2D);
    assert_eq!(ui.toasts.len(), 1);
}

#[test]
fn place_card_builders_cover_window_door_printer_and_wc_distinctly() {
    for kind in ["window", "door", "printer", "wc"] {
        let card = build_place_card_model(kind, &Default::default());
        assert_ne!(card.kind_key, "desks", "{kind} must not fall back to generic desks card");
    }
}

#[test]
fn quality_tier_timeline_fetch_and_replay_seek_wire_cleanly() {
    let mut ui = UiState::default();
    assert_eq!(ui.quality_tier, station_3d::QualityTier::High);

    let result = station_core::shared::timeline::TimelineResult {
        from: 1_700_000_000_000,
        to: 1_700_003_600_000,
        rows: vec![station_core::shared::timeline::TimelineRow {
            key: "s1".to_owned(),
            sess: "s1".to_owned(),
            agent: None,
            name: "proj".to_owned(),
            title: None,
            desk: 0,
            spans: vec![(
                1_700_000_060_000,
                1_700_000_120_000,
                "edit".to_owned(),
                "Edit".to_owned(),
            )],
            marks: vec![],
            totals: station_core::shared::timeline::TimelineTotals {
                work: 60_000,
                wait: 0,
                turn: 0,
                prompts: 1,
            },
        }],
        totals: station_core::shared::timeline::TimelineTotals {
            work: 60_000,
            wait: 0,
            turn: 0,
            prompts: 1,
        },
    };
    let ds = timeline_result_to_drawer_state(TimelineRange::OneHour, &result);
    assert_eq!(ds.spans.len(), 1);
    assert_eq!(ds.spans[0].kind, "edit");
    assert_eq!(
        station_ui::drawers::modals::span_click_seek_target_ms(ds.spans[0].start_ms),
        1_700_000_045_000
    );

    ui.timeline = ds;
    let csv = station_ui::drawers::modals::export_timeline_csv(&ui.timeline.spans);
    assert!(csv.starts_with('\u{FEFF}'));
    assert!(csv.contains("proj"));
}

#[test]
fn structured_chat_cards_work_loop_deny_ci_survive_both_in_process_and_attached_http() {
    let dir = tempfile::tempdir().unwrap();
    let mut office = station_core::state::sessions::OfficeState::new(dir.path().to_path_buf());
    office.chat.work_card(
        "codex",
        "proj",
        serde_json::json!({ "state": "done", "result": "Shipped feature" }),
        10_000,
    );
    office.chat.loop_card(
        "claude",
        "proj",
        serde_json::json!({ "tool": "bash", "tries": 4, "mins": 10 }),
        10_100,
    );
    office.chat.deny_card(
        "opencode",
        "proj",
        serde_json::json!({ "tool": "bash", "detail": "rm -rf /tmp/x" }),
        10_200,
    );
    office.chat.ci_card(
        "claude",
        "proj",
        serde_json::json!({ "workflow": "CI", "branch": "main", "conclusion": "failure" }),
        10_300,
    );

    let mut ui = UiState::default();
    sync_office_chat_to_ui(&office, &mut ui);
    for role in ["work", "loop", "deny", "ci"] {
        let msg = ui
            .chat
            .iter()
            .find(|m| m.role == role)
            .unwrap_or_else(|| panic!("InProcess sync dropped {role} card"));
        assert!(!msg.text.is_empty(), "{role} summary text must not be empty");
    }

    let raw_json = serde_json::json!({
        "msgs": [
            { "id": "m1", "kind": "work", "from": "codex", "name": "proj", "text": "", "at": 10000, "work": { "state": "done", "result": "OK" } },
            { "id": "m2", "kind": "loop", "from": "claude", "name": "proj", "text": "", "at": 10100, "loop": { "tool": "edit", "tries": 3, "mins": 5 } },
            { "id": "m3", "kind": "deny", "from": "opencode", "name": "proj", "text": "", "at": 10200, "deny": { "tool": "bash", "detail": "git push" } },
            { "id": "m4", "kind": "ci", "from": "claude", "name": "proj", "text": "", "at": 10300, "ci": { "workflow": "Test", "branch": "feat", "conclusion": "failure" } }
        ]
    });
    let (parsed, _, _) = parse_chat_from_json(&raw_json);
    assert_eq!(parsed.len(), 4);
    for role in ["work", "loop", "deny", "ci"] {
        let msg = parsed
            .iter()
            .find(|m| m.role == role)
            .unwrap_or_else(|| panic!("AttachedHttp parse dropped {role} card"));
        assert!(!msg.text.is_empty(), "{role} parsed summary must not be empty");
    }
}

#[test]
fn parse_feed_from_json_returns_newest_30_items() {
    let feed: Vec<Value> = (0..40)
        .map(|i| {
            json!({
                "ts": 1_700_000_000_000u64 + i * 1000,
                "sess": "s1",
                "name": "repo",
                "type": "tool",
                "label": format!("ev-{i}")
            })
        })
        .collect();
    let out = parse_feed_from_json(&json!({ "feed": feed }));
    assert_eq!(out.len(), 30);
    assert_eq!(out[0].message, "ev-39");
}

#[test]
fn fetch_timeline_remote_sends_from_and_to_query_params() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().to_path_buf();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let replay_dir = data_dir.join("replay");
    std::fs::create_dir_all(&replay_dir).unwrap();

    let now = now_ms();
    let t_start = now.saturating_sub(7_200_000);
    let t_stop = now.saturating_sub(6_900_000);
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let lines = format!(
        "{}\n{}\n",
        json!({
            "t": t_start,
            "m": { "k": "ev", "e": { "sess": "s1", "type": "prompt", "label": "old work", "ts": t_start }, "s": { "id": "s1", "name": "proj", "status": "work" } }
        }),
        json!({
            "t": t_stop,
            "m": { "k": "ev", "e": { "sess": "s1", "type": "stop", "label": "proj", "ts": t_stop }, "s": { "id": "s1", "name": "proj", "status": "rest" } }
        })
    );
    std::fs::write(replay_dir.join(format!("{day}.jsonl")), lines).unwrap();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let daemon = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        false,
    );
    let attached = LiveServerBridge::connect_or_start(
        data_dir,
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        true,
    );
    assert_eq!(attached.mode(), BridgeMode::AttachedHttp);

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(attached)
        .add_event::<AppExit>()
        .add_systems(Update, (sync_live_state_to_ui, process_ui_actions).chain());

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::FetchTimeline(TimelineRange::OneHour));
    }
    app.update();

    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let mut loaded = false;
    while std::time::Instant::now() < deadline {
        app.update();
        let ui = app.world().resource::<UiState>();
        if ui.timeline.loaded_range == Some(TimelineRange::OneHour) {
            loaded = true;
            assert!(
                ui.timeline.spans.is_empty(),
                "1h range must exclude 2h-old span when from/to are sent"
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(loaded, "timeline 1h fetch did not complete");
    drop(daemon);
}

#[test]
fn replay_speed_accepts_all_ui_presets_up_to_120() {
    let dir = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let spec = LayoutSpec::for_layout(station_3d::OfficeLayout::Pro);
    let rig = station_3d::camera::CameraRig::from_layout(&spec);

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets, "en"))
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(rig)
        .insert_resource(station_3d::replay::ReplayState::default())
        .add_event::<station_3d::WorkerSelected>()
        .add_event::<station_3d::interact::PropActivated>()
        .add_event::<AppExit>()
        .add_plugins(LiveServerBridgePlugin {
            data_dir: dir.path().to_path_buf(),
            assets_dir: assets,
            host: "127.0.0.1".to_owned(),
            port: 0,
            start_http: false,
        });

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::ReplaySetSpeed(120.0));
    }
    app.update();

    let ui = app.world().resource::<UiState>();
    let rep = app.world().resource::<station_3d::replay::ReplayState>();
    assert!((ui.replay_speed - 120.0).abs() < 0.01, "got ui.replay_speed={}", ui.replay_speed);
    assert!((rep.speed - 120.0).abs() < 0.01, "got rep.speed={}", rep.speed);
}

#[test]
fn group_chat_rewrite_writes_to_chat_draft_not_compose_draft() {
    let dir = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let bridge = LiveServerBridge::connect_or_start(
        dir.path().to_path_buf(),
        assets.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let async_tx = bridge.async_tx.clone();

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.compose_draft = "keep".to_owned();
    ui.chat_draft = "orig".to_owned();

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets, "en"))
        .insert_resource(ui)
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, (sync_live_state_to_ui, process_ui_actions).chain());

    async_tx
        .try_send(BridgeAsyncResult::RewriteResult {
            target: RewriteTarget::GroupChat,
            res: Ok("rewritten".to_owned()),
        })
        .unwrap();
    app.update();

    let ui = app.world().resource::<UiState>();
    assert_eq!(ui.chat_draft, "rewritten");
    assert_eq!(ui.compose_draft, "keep");
}

#[test]
fn attached_http_initial_feed_seeds_watermark_without_replaying_history() {
    let dir = tempfile::tempdir().unwrap();
    let (action_tx, _action_rx) = mpsc::channel(8);
    let (query_tx, _query_rx) = mpsc::channel(8);
    let (shutdown, _rx) = watch::channel(false);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);

    let snapshot = Arc::new(Mutex::new(RemoteSnapshot {
        has_snapshot: true,
        feed: vec![FeedEntry {
            session_id: "s1".to_owned(),
            ts_label: "09:00".to_owned(),
            agent: "claude".to_owned(),
            message: "old historical fail".to_owned(),
            level: "err".to_owned(),
            kind: "fail".to_owned(),
            attention: true,
        }],
        ..Default::default()
    }));

    let bridge = LiveServerBridge {
        backend: BridgeBackend::AttachedHttp {
            snapshot: snapshot.clone(),
            action_tx,
            query_tx,
            _shutdown: shutdown,
        },
        data_dir: dir.path().to_path_buf(),
        assets_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
        port: 4310,
        sync_timer: Timer::from_seconds(0.5, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: false,
        banner_pushed: true,
        seen_perm_ids: HashSet::new(),
        dismissed_ci_ids: HashSet::new(),
        last_window_focused: None,
        feed_watermark_seeded: false,
        last_seen_feed_id: 0,
        last_remote_feed_sig: None,
        last_session_statuses: HashMap::new(),
        weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        toast_tx,
        toast_rx,
        async_tx,
        async_rx,
    };
    let mut ui = UiState::default();
    ui.show_tool_toasts = true;

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(bridge)
        .insert_resource(ui)
        .add_systems(Update, sync_live_state_to_ui);

    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(600));
    app.update();
    assert!(
        app.world().resource::<UiState>().toasts.is_empty(),
        "initial AttachedHttp snapshot must seed feed watermark without replaying historical feed events"
    );

    // Next snapshot with a genuinely new live fail must emit a toast.
    snapshot.lock().unwrap().feed.insert(
        0,
        FeedEntry {
            session_id: "s1".to_owned(),
            ts_label: "09:05".to_owned(),
            agent: "claude".to_owned(),
            message: "fresh live fail".to_owned(),
            level: "err".to_owned(),
            kind: "fail".to_owned(),
            attention: true,
        },
    );
    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(600));
    app.update();
    let toasts = &app.world().resource::<UiState>().toasts;
    assert_eq!(toasts.len(), 1, "post-seed AttachedHttp feed item must emit toast");
    assert_eq!(toasts[0].body, "fresh live fail");
}

#[test]
fn in_process_start_task_sheet_creates_work_card_and_wires_stop_with_meta() {
    let dir = tempfile::tempdir().unwrap();
    let repo_dir = dir.path().join("repo");
    std::fs::create_dir_all(&repo_dir).unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let harnesses = Arc::new(station_launcher::HarnessService::new_win32(
        dir.path().to_path_buf(),
        PathBuf::from("agents-station.exe"),
        4310,
    ));
    let harness_api: Arc<dyn station_core::http::HarnessApi> = harnesses.clone();
    let app_state = Arc::new(AppState::new(dir.path().to_path_buf(), Some(harness_api)).unwrap());
    app_state.tasks.lock().unwrap().set_command_override(Arc::new(|_req, _id| {
        #[cfg(windows)]
        let spec = station_core::state::tasks::TaskCommandSpec {
            program: PathBuf::from("cmd"),
            args: vec![
                "/c".to_owned(),
                "ping".to_owned(),
                "-n".to_owned(),
                "4".to_owned(),
                "127.0.0.1".to_owned(),
            ],
            stdin_payload: None,
        };
        #[cfg(not(windows))]
        let spec = station_core::state::tasks::TaskCommandSpec {
            program: PathBuf::from("sleep"),
            args: vec!["3".to_owned()],
            stdin_payload: None,
        };
        Some(spec)
    }));

    let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let bridge = LiveServerBridge {
        backend: BridgeBackend::InProcess {
            app_state: app_state.clone(),
            harnesses,
            harness_poller,
            runtime_handle: Some(rt.handle().clone()),
            _shutdown: None,
        },
        data_dir: dir.path().to_path_buf(),
        assets_dir: assets_dir.clone(),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: false,
        banner_pushed: true,
        seen_perm_ids: HashSet::new(),
        dismissed_ci_ids: HashSet::new(),
        last_window_focused: None,
        feed_watermark_seeded: false,
        last_seen_feed_id: 0,
        last_remote_feed_sig: None,
        last_session_statuses: HashMap::new(),
        weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        toast_tx,
        toast_rx,
        async_tx,
        async_rx,
    };

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.push_action(UiAction::StartTaskSheet {
        agent: "claude".to_owned(),
        dir: repo_dir.to_string_lossy().into_owned(),
        text: "run audit".to_owned(),
        model: String::new(),
        photos: Vec::new(),
    });

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(ui)
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app.update();

    let mut found_work = false;
    for _ in 0..40 {
        if app_state
            .office
            .lock()
            .unwrap()
            .chat
            .msgs
            .iter()
            .any(|m| m.kind == "work")
        {
            found_work = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(found_work, "InProcess StartTaskSheet must create GroupChat work card via spawn_work_with_card");

    let tid = app_state
        .office
        .lock()
        .unwrap()
        .chat
        .msgs
        .iter()
        .find(|m| m.kind == "work")
        .and_then(|m| m.work.as_ref())
        .and_then(|w| w.get("task"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if !tid.is_empty() {
        app.world_mut()
            .resource_mut::<UiState>()
            .push_action(UiAction::StopSessionTask { session_id: tid });
        app.update();
        let mut done_card = false;
        for _ in 0..40 {
            if app_state
                .office
                .lock()
                .unwrap()
                .chat
                .msgs
                .iter()
                .any(|m| {
                    m.kind == "work"
                        && m.work
                            .as_ref()
                            .and_then(|w| w.get("state"))
                            .and_then(Value::as_str)
                            .is_some_and(|st| st != "work")
                })
            {
                done_card = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(done_card, "InProcess StopSessionTask must invoke done callback to finish work card");
    }
}

#[test]
fn in_process_stop_session_task_runs_on_done_in_tokio_runtime() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = tempfile::tempdir().unwrap();
    let repo_dir = dir.path().join("repo");
    std::fs::create_dir_all(&repo_dir).unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let harnesses = Arc::new(station_launcher::HarnessService::new_win32(
        dir.path().to_path_buf(),
        PathBuf::from("agents-station.exe"),
        4310,
    ));
    let harness_api: Arc<dyn station_core::http::HarnessApi> = harnesses.clone();
    let app_state = Arc::new(AppState::new(dir.path().to_path_buf(), Some(harness_api)).unwrap());
    app_state.tasks.lock().unwrap().set_command_override(Arc::new(|_req, _id| {
        #[cfg(windows)]
        let spec = station_core::state::tasks::TaskCommandSpec {
            program: PathBuf::from("cmd"),
            args: vec![
                "/c".to_owned(),
                "ping".to_owned(),
                "-n".to_owned(),
                "6".to_owned(),
                "127.0.0.1".to_owned(),
            ],
            stdin_payload: None,
        };
        #[cfg(not(windows))]
        let spec = station_core::state::tasks::TaskCommandSpec {
            program: PathBuf::from("sleep"),
            args: vec!["5".to_owned()],
            stdin_payload: None,
        };
        Some(spec)
    }));

    let done_flag = Arc::new(AtomicBool::new(false));
    let done_flag_cb = Arc::clone(&done_flag);
    let tid = {
        let _guard = rt.enter();
        let res = station_core::state::tasks::TaskManager::dispatch_work(
            Arc::clone(&app_state.tasks),
            station_core::state::tasks::WorkRequest {
                dir: repo_dir.to_string_lossy().into_owned(),
                text: "stop on non-tokio thread".to_owned(),
                agent: "claude".to_owned(),
                ..Default::default()
            },
            1_000,
            None,
            Some(Arc::new(move |_rec| {
                // Must execute inside Tokio runtime, never synchronously on Bevy thread.
                tokio::spawn(async {});
                done_flag_cb.store(true, Ordering::SeqCst);
            })),
        );
        res["task"]["id"].as_str().unwrap().to_owned()
    };

    let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let bridge = LiveServerBridge {
        backend: BridgeBackend::InProcess {
            app_state: app_state.clone(),
            harnesses,
            harness_poller,
            runtime_handle: Some(rt.handle().clone()),
            _shutdown: None,
        },
        data_dir: dir.path().to_path_buf(),
        assets_dir: assets_dir.clone(),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: false,
        banner_pushed: true,
        seen_perm_ids: HashSet::new(),
        dismissed_ci_ids: HashSet::new(),
        last_window_focused: None,
        feed_watermark_seeded: false,
        last_seen_feed_id: 0,
        last_remote_feed_sig: None,
        last_session_statuses: HashMap::new(),
        weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        toast_tx,
        toast_rx,
        async_tx,
        async_rx,
    };

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.push_action(UiAction::StopSessionTask { session_id: tid });

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(ui)
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    // Run outside any Tokio runtime on the Bevy thread.
    app.update();

    for _ in 0..20 {
        if done_flag.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        done_flag.load(Ordering::SeqCst),
        "StopSessionTask done callback must run inside Tokio runtime"
    );
}

#[test]
fn cancel_timelapse_clip_resets_replay_recording() {
    let dir = tempfile::tempdir().unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let bridge = LiveServerBridge::connect_or_start(
        dir.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.replay_recording = true;
    ui.timelapse_recording = true;
    ui.push_action(UiAction::CancelTimelapseClip);

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(ui)
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app.update();

    let ui = app.world().resource::<UiState>();
    assert!(!ui.replay_recording);
    assert!(!ui.timelapse_recording);
}

#[test]
fn in_process_start_task_sheet_rejects_unc_path() {
    let dir = tempfile::tempdir().unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let harnesses = Arc::new(station_launcher::HarnessService::new_win32(
        dir.path().to_path_buf(),
        PathBuf::from("agents-station.exe"),
        4310,
    ));
    let harness_api: Arc<dyn station_core::http::HarnessApi> = harnesses.clone();
    let app_state = Arc::new(AppState::new(dir.path().to_path_buf(), Some(harness_api)).unwrap());
    let harness_poller = HarnessPoller::spawn(harnesses.clone(), HARNESS_POLL_INTERVAL);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let bridge = LiveServerBridge {
        backend: BridgeBackend::InProcess {
            app_state: app_state.clone(),
            harnesses,
            harness_poller,
            runtime_handle: None,
            _shutdown: None,
        },
        data_dir: dir.path().to_path_buf(),
        assets_dir: assets_dir.clone(),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: false,
        banner_pushed: true,
        seen_perm_ids: HashSet::new(),
        dismissed_ci_ids: HashSet::new(),
        last_window_focused: None,
        feed_watermark_seeded: false,
        last_seen_feed_id: 0,
        last_remote_feed_sig: None,
        last_session_statuses: HashMap::new(),
        weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        toast_tx,
        toast_rx,
        async_tx,
        async_rx,
    };

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.push_action(UiAction::StartTaskSheet {
        agent: "claude".to_owned(),
        dir: r"/\attacker\share".to_owned(),
        text: "run audit".to_owned(),
        model: String::new(),
        photos: Vec::new(),
    });

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(ui)
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app.update();

    assert!(
        app_state.steer_queue.lock().unwrap().is_empty(),
        "UNC StartTaskSheet must not enqueue into steer_queue"
    );
    assert!(
        app_state.tasks.lock().unwrap().list().is_empty(),
        "UNC StartTaskSheet must not register any task"
    );
    assert!(
        !app.world().resource::<UiState>().toasts.is_empty(),
        "UNC StartTaskSheet must surface an error toast"
    );
}

#[test]
fn attached_http_snapshot_populates_kpis_and_session_pinned() {
    let snap_lock = Arc::new(Mutex::new(RemoteSnapshot::default()));
    let mut feed = Vec::new();
    for i in 0..12 {
        feed.push(json!({ "ts": 1000 + i, "sess": "s1", "name": "claude", "type": "bash", "label": "cargo test" }));
    }
    for i in 0..10 {
        feed.push(json!({ "ts": 2000 + i, "sess": "s2", "name": "codex", "type": "read", "label": "main.rs" }));
    }
    for i in 0..13 {
        feed.push(json!({ "ts": 3000 + i, "sess": "s1", "name": "claude", "type": "edit", "label": "lib.rs" }));
    }
    let val = json!({
        "sessions": [
            { "id": "s1", "agent": "claude", "name": "app", "status": "work", "tool_calls": 5, "edits": 2 },
            { "id": "s2", "agent": "codex", "name": "core", "status": "rest", "toolCalls": 3, "edits": 4 }
        ],
        "pins": { "s1": ["keep clean"], "s2": [] },
        "feed": feed
    });

    apply_snapshot_to_remote(&snap_lock, &val);
    let snap = snap_lock.lock().unwrap().clone();
    let mut ui = UiState::default();
    apply_remote_snapshot_to_ui(&snap, &mut ui);

    assert_eq!(ui.kpi_tasks, 8);
    assert_eq!(ui.kpi_edits, 6);
    assert_eq!(ui.kpi_cmds, 12);
    assert_eq!(ui.kpi_reads, 10);
    assert!(ui.sessions.iter().find(|s| s.id == "s1").unwrap().pinned);
    assert!(!ui.sessions.iter().find(|s| s.id == "s2").unwrap().pinned);
}

#[test]
fn attached_http_ci_dismiss_posts_dismiss_op_to_api_ci() {
    let dir = tempfile::tempdir().unwrap();
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let (action_tx, mut action_rx) = mpsc::channel(REMOTE_ACTION_QUEUE_CAP);
    let (query_tx, _query_rx) = mpsc::channel(REMOTE_ACTION_QUEUE_CAP);
    let (shutdown, _) = watch::channel(false);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let bridge = LiveServerBridge {
        backend: BridgeBackend::AttachedHttp {
            snapshot: Arc::new(Mutex::new(RemoteSnapshot::default())),
            action_tx,
            query_tx,
            _shutdown: shutdown,
        },
        data_dir: dir.path().to_path_buf(),
        assets_dir: assets_dir.clone(),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: false,
        banner_pushed: true,
        seen_perm_ids: HashSet::new(),
        dismissed_ci_ids: HashSet::new(),
        last_window_focused: None,
        feed_watermark_seeded: false,
        last_seen_feed_id: 0,
        last_remote_feed_sig: None,
        last_session_statuses: HashMap::new(),
        weather_fetch_in_flight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        toast_tx,
        toast_rx,
        async_tx,
        async_rx,
    };

    let mut ui = UiState::default();
    ui.push_action(UiAction::CiDismiss {
        id: "ci-42".to_owned(),
    });

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(ui)
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app.update();

    assert!(
        app.world()
            .resource::<LiveServerBridge>()
            .dismissed_ci_ids
            .contains("ci-42")
    );
    let cmd = action_rx
        .try_recv()
        .expect("AttachedHttp CiDismiss must send /api/ci dismiss command");
    assert_eq!(cmd.path, "/api/ci");
    assert_eq!(cmd.body, json!({ "id": "ci-42", "op": "dismiss" }));
    assert_eq!(cmd.refresh, RefreshKind::Chat);
}

#[test]
fn sync_portraits_and_world_unload_prune_user_textures_and_session_logs() {
    let mut app = App::new();
    let mut imgs = Assets::<Image>::default();
    let mut studio = station_3d::PortraitStudio::default();
    let mut user_textures = bevy_egui::EguiUserTextures::default();

    let mut cfg1 = station_3d::chibi::ChibiConfig::for_agent("claude", "App", 0);
    cfg1.look = station_3d::ChibiLook::Pixar;
    let mut cfg2 = station_3d::chibi::ChibiConfig::for_agent("codex", "Core", 1);
    cfg2.look = station_3d::ChibiLook::Pixar;
    let h1 = studio.queue_headshot(
        &mut imgs,
        station_3d::portrait_headshot_key(station_3d::ChibiLook::Pixar, "s1"),
        cfg1,
        0,
    );
    let h2 = studio.queue_headshot(
        &mut imgs,
        station_3d::portrait_headshot_key(station_3d::ChibiLook::Pixar, "s2"),
        cfg2,
        1,
    );
    let tex1 = user_textures.add_image(h1.clone());
    let tex2 = user_textures.add_image(h2.clone());

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.sessions = vec![SessionCard {
        id: "s1".to_owned(),
        agent: "claude".to_owned(),
        project: "App".to_owned(),
        ..Default::default()
    }];
    ui.portraits.headshots.insert("s1".to_owned(), tex1);
    ui.portraits.headshots.insert("s2".to_owned(), tex2);
    ui.portraits.pixar_card = Some(tex1);
    ui.session_logs.insert(
        "s1".to_owned(),
        vec![SessionLogItem {
            role: "user".to_owned(),
            text: "keep".to_owned(),
            ts: "10:00".to_owned(),
            tool_type: None,
        }],
    );
    ui.session_logs.insert(
        "s2".to_owned(),
        vec![SessionLogItem {
            role: "user".to_owned(),
            text: "drop".to_owned(),
            ts: "10:01".to_owned(),
            tool_type: None,
        }],
    );

    app.insert_resource(imgs)
        .insert_resource(studio)
        .insert_resource(user_textures)
        .insert_resource(ui)
        .add_systems(Update, sync_portraits_to_ui_system);
    app.update();

    let ui_res = app.world().resource::<UiState>();
    assert!(ui_res.session_logs.contains_key("s1"));
    assert!(!ui_res.session_logs.contains_key("s2"));
    assert!(ui_res.portraits.headshots.contains_key("s1"));
    assert!(!ui_res.portraits.headshots.contains_key("s2"));

    let ut_res = app.world().resource::<bevy_egui::EguiUserTextures>();
    assert!(ut_res.image_id(&h1).is_some());
    assert!(
        ut_res.image_id(&h2).is_none(),
        "disappeared session texture must be removed from EguiUserTextures"
    );
    assert!(
        app.world().resource::<Assets<Image>>().get(&h2).is_none(),
        "disappeared session portrait image must be freed from Assets<Image>"
    );

    // World purge helper must also unregister remaining handles from EguiUserTextures and clear UiPortraitCache.
    app.world_mut()
        .resource_scope(|world, mut studio: Mut<station_3d::PortraitStudio>| {
            world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                world.resource_scope(|world, mut ut: Mut<bevy_egui::EguiUserTextures>| {
                    world.resource_scope(|world, mut ui: Mut<UiState>| {
                        let mut cmds = world.commands();
                        purge_portraits_and_textures(
                            &mut cmds,
                            Some(&mut studio),
                            &mut imgs,
                            Some(&mut ut),
                            &mut ui,
                        );
                    });
                });
            });
        });
    app.world_mut().flush();

    let ui_after_purge = app.world().resource::<UiState>();
    assert!(ui_after_purge.portraits.headshots.is_empty());
    assert!(ui_after_purge.portraits.pixar_card.is_none());
    assert!(ui_after_purge.portraits.toy_card.is_none());
    assert!(
        app.world()
            .resource::<bevy_egui::EguiUserTextures>()
            .image_id(&h1)
            .is_none(),
        "world purge must remove remaining portrait handles from EguiUserTextures"
    );
    assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);
}
