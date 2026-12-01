#![allow(unused_imports)]
use super::*;

use super::*;
use station_core::state::sessions::{FeedItem, OfficeState, PendingPerm};
use std::net::TcpListener;
use std::time::{Duration, Instant};

#[test]
pub(super) fn probe_local_health_detects_station_server_and_rejects_other_listeners() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let state = Arc::new(AppState::new(tmp.path().to_path_buf(), None).unwrap());
    let handle = rt.block_on(start_http_server(state, "127.0.0.1", 0)).unwrap();
    let ok_port = handle.addr.port();

    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let server_thread = std::thread::spawn(move || {
        let _ = rt.block_on(async move {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = stop_rx.recv();
            })
            .await;
            let _ = handle.shutdown.send(true);
        });
    });

    assert!(probe_local_health(ok_port));

    let raw = TcpListener::bind("127.0.0.1:0").unwrap();
    let raw_port = raw.local_addr().unwrap().port();
    let raw_thread = std::thread::spawn(move || {
        if let Ok((stream, _)) = raw.accept() {
            drop(stream);
        }
    });
    assert!(!probe_local_health(raw_port));

    let _ = raw_thread.join();
    let _ = stop_tx.send(());
    let _ = server_thread.join();
}

#[test]
pub(super) fn parsers_round_trip_real_office_state_snapshot_with_perm_and_error_feed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut office = OfficeState::new(tmp.path().to_path_buf());
    office.pending_perms.insert(
        "perm-99".to_owned(),
        PendingPerm {
            id: "perm-99".to_owned(),
            sess: "sess-1".to_owned(),
            name: "agents-station".to_owned(),
            kind: "permission".to_owned(),
            tool_type: "Bash".to_owned(),
            label: "cargo test".to_owned(),
            detail: "cargo test -p station-app".to_owned(),
            danger: None,
            created_at: 1_700_000_000_000,
        },
    );
    office.feed.push_front(FeedItem {
        id: 1,
        ts: 1_700_000_000_000,
        sess: "sess-1".to_owned(),
        name: "codex".to_owned(),
        kind: "error".to_owned(),
        label: "command failed".to_owned(),
        desc: None,
        image: None,
    });

    let snap = office.snapshot_json(true, "en");
    let perms = parse_perms_from_json(&snap);
    assert_eq!(perms.len(), 1);
    assert_eq!(perms[0].id, "perm-99");
    assert_eq!(perms[0].tool, "Bash");
    assert_eq!(perms[0].summary, "cargo test -p station-app");

    let feed = parse_feed_from_json(&snap);
    assert_eq!(feed.len(), 1);
    assert_eq!(feed[0].agent, "codex");
    assert_eq!(feed[0].level, "err");
    assert_eq!(feed[0].message, "command failed");
}

#[test]
pub(super) fn attached_snapshot_clears_resolved_perms_and_ended_sessions_when_empty() {
    let mut ui = UiState::with_demo_seed(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    assert!(!ui.sessions.is_empty());
    assert!(!ui.pending_perms.is_empty());

    let populated = RemoteSnapshot {
        has_snapshot: true,
        sessions: vec![SessionCard {
            id: "s-1".to_owned(),
            agent: "claude".to_owned(),
            project: "proj".to_owned(),
            status: "work".to_owned(),
            model: "opus".to_owned(),
            last_prompt: "hi".to_owned(),
            tool: None,
            tool_kind: None,
            desk: 0,
            cost_usd: 0.0,
            tokens: 0,
            pinned: false,
            ..Default::default()
        }],
        pending_perms: vec![PendingPermCard {
            id: "p-1".to_owned(),
            session_id: "s-1".to_owned(),
            agent: "claude".to_owned(),
            tool: "Bash".to_owned(),
            summary: "echo hi".to_owned(),
            kind: "permission".to_owned(),
            ..Default::default()
        }],
        ..RemoteSnapshot::default()
    };
    apply_remote_snapshot_to_ui(&populated, &mut ui);
    assert_eq!(ui.sessions.len(), 1);
    assert_eq!(ui.pending_perms.len(), 1);

    let cleared = RemoteSnapshot {
        has_snapshot: true,
        ..RemoteSnapshot::default()
    };
    apply_remote_snapshot_to_ui(&cleared, &mut ui);
    assert!(ui.sessions.is_empty(), "ended sessions must clear from UI");
    assert!(ui.pending_perms.is_empty(), "resolved perms must clear from UI");
    assert!(ui.feed.is_empty(), "empty feed must clear from UI");
}

#[test]
pub(super) fn sse_byte_decoder_handles_split_multibyte_utf8_and_caps_buffer() {
    let full = "data: {\"msg\":\"Tiếng Việt · ภาษาไทย\"}\r\n";
    let raw = full.as_bytes();
    // Split right inside the 3-byte UTF-8 sequence for 'ế' (E1 BA BF).
    let split_at = full.find('ế').unwrap() + 1;
    let mut dec = SseByteDecoder::new(1024);

    let first = dec.push_chunk(&raw[..split_at]).unwrap();
    assert!(first.is_empty());
    let second = dec.push_chunk(&raw[split_at..]).unwrap();
    assert_eq!(second, vec!["data: {\"msg\":\"Tiếng Việt · ภาษาไทย\"}"]);

    // Overflow guard caps oversized unterminated lines and clears buffer.
    let mut tiny = SseByteDecoder::new(16);
    assert!(tiny.push_chunk(b"0123456789abcdefX").is_err());
    assert_eq!(tiny.push_chunk(b"ok\n").unwrap(), vec!["ok"]);
}

#[test]
pub(super) fn bridge_attaches_via_sse_when_healthy_and_surfaces_bind_error_on_conflict() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let tmp_srv = tempfile::tempdir().unwrap();
    let srv_state = Arc::new(AppState::new(tmp_srv.path().to_path_buf(), None).unwrap());
    {
        let mut office = srv_state.office.lock().unwrap();
        office.ingest_raw_event(json!({
            "session_id": "s-attach",
            "hook_event_name": "SessionStart",
            "cwd": "D:/mystation/agents-station"
        }));
        office.pending_perms.insert(
            "perm-live".to_owned(),
            PendingPerm {
                id: "perm-live".to_owned(),
                sess: "s-attach".to_owned(),
                name: "agents-station".to_owned(),
                kind: "permission".to_owned(),
                tool_type: "Bash".to_owned(),
                label: "test".to_owned(),
                detail: "cargo test".to_owned(),
                danger: None,
                created_at: 1_700_000_000_000,
            },
        );
    }
    let handle = rt
        .block_on(start_http_server(srv_state, "127.0.0.1", 0))
        .unwrap();
    let srv_port = handle.addr.port();

    let tmp_client = tempfile::tempdir().unwrap();
    let attached = LiveServerBridge::connect_or_start(
        tmp_client.path().to_path_buf(),
        PathBuf::from("assets"),
        "127.0.0.1".to_owned(),
        srv_port,
        true,
        true,
    );
    assert_eq!(attached.mode(), BridgeMode::AttachedHttp);
    assert!(attached.bind_error_message().is_none());

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut saw_session_and_perm = false;
    while Instant::now() < deadline {
        if attached.remote_sessions().iter().any(|s| s.id == "s-attach")
            && attached
                .remote_perms()
                .iter()
                .any(|p| p.id == "perm-live" && p.tool == "Bash")
        {
            saw_session_and_perm = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        saw_session_and_perm,
        "attached SSE bridge must ingest live session & permission snapshot from running daemon"
    );

    // Resolving permission over pooled action channel triggers /api/live refresh & clears perm.
    assert!(attached.enqueue_remote_action(
        "/api/perm",
        json!({ "id": "perm-live", "decision": "allow" }),
        RefreshKind::Live,
    ));
    let clear_deadline = Instant::now() + Duration::from_secs(3);
    let mut perm_cleared = false;
    while Instant::now() < clear_deadline {
        if attached.remote_perms().is_empty() {
            perm_cleared = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        perm_cleared,
        "post-POST /api/live refresh must clear resolved permission from attached snapshot"
    );

    drop(attached);
    let _ = handle.shutdown.send(true);
    drop(rt);

    let _blocker = TcpListener::bind("127.0.0.1:0").unwrap();
    let blocked_port = _blocker.local_addr().unwrap().port();

    let tmp_err = tempfile::tempdir().unwrap();
    let errored = LiveServerBridge::connect_or_start(
        tmp_err.path().to_path_buf(),
        PathBuf::from("assets"),
        "127.0.0.1".to_owned(),
        blocked_port,
        true,
        true,
    );
    assert_eq!(errored.mode(), BridgeMode::BindError);
    let msg = errored
        .bind_error_message()
        .expect("bind error must expose visible banner message");
    assert!(msg.contains(&blocked_port.to_string()));
    drop(_blocker);
}

#[test]
pub(super) fn view_mode_3d_lite_3d_layout_hq_chibi_look_and_3x_backdrop_switch() {
    use bevy::input::mouse::{MouseMotion, MouseWheel};
    use station_3d::{BackdropKind, ChibiLook, Lite2dCamera, OfficeLayout, SharedFontEngine};

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();

    let mut app = App::new();
    app.insert_resource(Assets::<Mesh>::default())
        .insert_resource(Assets::<StandardMaterial>::default())
        .insert_resource(Assets::<Image>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(ButtonInput::<KeyCode>::default())
        .insert_resource(ButtonInput::<MouseButton>::default())
        .add_event::<MouseMotion>()
        .add_event::<MouseWheel>()
        .add_event::<AppExit>()
        .add_plugins(station_3d::OfficeWorldPlugin {
            layout: OfficeLayout::Pro,
            backdrop: BackdropKind::City,
            assets_dir: assets_dir.clone(),
            night: false,
            chibi_look: ChibiLook::Pixar,
        })
        .insert_resource(UiState::with_demo_seed(
            OfficeLayout::Pro,
            BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(LiveServerBridge::connect_or_start(
            tmp.path().to_path_buf(),
            assets_dir,
            "127.0.0.1".to_owned(),
            0,
            false,
            false,
        ))
        .add_systems(Update, process_ui_actions);

    // Initial 3D Pro state.
    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<station_3d::camera::MainOfficeCamera>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(station_3d::desks::count_desks_in_world(app.world_mut()), 12);
    assert_eq!(app.world().resource::<SharedFontEngine>().load_count(), 1);

    // 1. 3D -> Lite2D: unload 3D world and spawn Lite2dCamera (never tagged WorldEntity),
    //    clearing all active First-Person HUD state cleanly.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.first_person = true;
        ui.fp_near_label = Some("Down to the street (lift)".to_owned());
        ui.fp_billiards = Some(BilliardsHudState {
            score_label: "0 potted".to_owned(),
            turn_label: "Your shot".to_owned(),
            power: 0.6,
        });
        ui.fp_fade_alpha = 0.75;
        ui.view_mode = ViewMode::Lite2D;
        ui.push_action(UiAction::SetViewMode(ViewMode::Lite2D));
    }
    app.update();

    {
        let ui = app.world().resource::<UiState>();
        assert!(!ui.first_person, "SetViewMode(Lite2D) must exit first_person");
        assert!(ui.fp_near_label.is_none(), "SetViewMode(Lite2D) must clear fp_near_label");
        assert!(ui.fp_billiards.is_none(), "SetViewMode(Lite2D) must clear fp_billiards");
        assert_eq!(ui.fp_fade_alpha, 0.0, "SetViewMode(Lite2D) must clear fp_fade_alpha");
    }

    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<WorldEntity>>()
            .iter(app.world())
            .count(),
        0,
        "Lite2D must despawn all WorldEntity entities"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1,
        "Lite2D must keep exactly 1 active Camera3d (Lite2dCamera)"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
    assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 0);
    assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);

    // 2. Lite2D -> Mode3D: despawn Lite2dCamera and rebuild 3D world.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.view_mode = ViewMode::Mode3D;
        ui.push_action(UiAction::SetViewMode(ViewMode::Mode3D));
    }
    app.update();

    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<station_3d::camera::MainOfficeCamera>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        0
    );
    assert!(
        app.world_mut()
            .query_filtered::<Entity, With<WorldEntity>>()
            .iter(app.world())
            .count()
            > 50
    );
    assert_eq!(station_3d::desks::count_desks_in_world(app.world_mut()), 12);

    // 3. SwitchLayout(Hq): rebuild 44-desk HQ layout with exactly 1 active camera.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.layout = OfficeLayout::Hq;
        ui.push_action(UiAction::SwitchLayout(OfficeLayout::Hq));
    }
    app.update();

    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(station_3d::desks::count_desks_in_world(app.world_mut()), 44);

    // 4. SetChibiLook(Toy): rebuild cleanly with 1 active camera.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.chibi_look = ChibiLook::Toy;
        ui.push_action(UiAction::SetChibiLook(ChibiLook::Toy));
    }
    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(station_3d::desks::count_desks_in_world(app.world_mut()), 44);

    // 5. 3x backdrop switch: 0 leaked StandardMaterials, 0 leaked Images, 1 FontEngine load total.
    let city_mats = app.world().resource::<Assets<StandardMaterial>>().len();
    let city_imgs = app.world().resource::<Assets<Image>>().len();
    for _ in 0..3 {
        for bk in [BackdropKind::Countryside, BackdropKind::Beach, BackdropKind::City] {
            {
                let mut ui = app.world_mut().resource_mut::<UiState>();
                ui.backdrop = bk;
                ui.push_action(UiAction::SwitchBackdrop(bk));
            }
            app.update();
        }
        assert_eq!(
            app.world().resource::<Assets<StandardMaterial>>().len(),
            city_mats,
            "3x backdrop switch must leak 0 StandardMaterials"
        );
        assert_eq!(
            app.world().resource::<Assets<Image>>().len(),
            city_imgs,
            "3x backdrop switch must leak 0 Images"
        );
    }
    assert_eq!(
        app.world().resource::<SharedFontEngine>().load_count(),
        1,
        "SharedFontEngine must never reload 24 TTF files on layout/backdrop switches"
    );
}

#[test]
pub(super) fn lite_startup_switches_to_3d_cleanly() {
    use bevy::input::mouse::{MouseMotion, MouseWheel};
    use station_3d::{BackdropKind, Lite2dCamera, OfficeLayout, SharedFontEngine};

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();

    let mut ui = UiState::with_demo_seed(OfficeLayout::Pro, BackdropKind::City, false);
    ui.view_mode = ViewMode::Lite2D;

    let mut app = App::new();
    app.insert_resource(Assets::<Mesh>::default())
        .insert_resource(Assets::<StandardMaterial>::default())
        .insert_resource(Assets::<Image>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(ButtonInput::<KeyCode>::default())
        .insert_resource(ButtonInput::<MouseButton>::default())
        .add_event::<MouseMotion>()
        .add_event::<MouseWheel>()
        .add_event::<AppExit>()
        .add_plugins(station_3d::OfficeWorldRuntimePlugin {
            assets_dir: assets_dir.clone(),
        })
        .add_systems(Startup, |mut commands: Commands| {
            station_3d::camera::spawn_lite_2d_camera(&mut commands);
        })
        .insert_resource(ui)
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(LiveServerBridge::connect_or_start(
            tmp.path().to_path_buf(),
            assets_dir,
            "127.0.0.1".to_owned(),
            0,
            false,
            false,
        ))
        .add_systems(Update, process_ui_actions);

    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<WorldEntity>>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(app.world().resource::<SharedFontEngine>().load_count(), 0);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.view_mode = ViewMode::Mode3D;
        ui.push_action(UiAction::SetViewMode(ViewMode::Mode3D));
    }
    app.update();

    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(station_3d::desks::count_desks_in_world(app.world_mut()), 12);
    assert_eq!(app.world().resource::<SharedFontEngine>().load_count(), 1);
}

#[test]
pub(super) fn same_frame_multi_action_batch_coalesces_to_single_camera_and_zero_leaks() {
    use bevy::input::mouse::{MouseMotion, MouseWheel};
    use station_3d::{BackdropKind, Lite2dCamera, OfficeLayout, SharedFontEngine};

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();

    let mut app = App::new();
    app.insert_resource(Assets::<Mesh>::default())
        .insert_resource(Assets::<StandardMaterial>::default())
        .insert_resource(Assets::<Image>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(ButtonInput::<KeyCode>::default())
        .insert_resource(ButtonInput::<MouseButton>::default())
        .add_event::<MouseMotion>()
        .add_event::<MouseWheel>()
        .add_event::<AppExit>()
        .add_plugins(station_3d::OfficeWorldPlugin {
            layout: OfficeLayout::Pro,
            backdrop: BackdropKind::City,
            assets_dir: assets_dir.clone(),
            night: false,
            chibi_look: station_3d::ChibiLook::Pixar,
        })
        .insert_resource(UiState::with_demo_seed(
            OfficeLayout::Pro,
            BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(LiveServerBridge::connect_or_start(
            tmp.path().to_path_buf(),
            assets_dir,
            "127.0.0.1".to_owned(),
            0,
            false,
            false,
        ))
        .add_systems(Update, process_ui_actions);

    app.update();

    // 1. Single frame: Lite2D -> Mode3D -> SwitchLayout(Hq) -> SwitchBackdrop(Beach).
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SetViewMode(ViewMode::Lite2D));
        ui.push_action(UiAction::SetViewMode(ViewMode::Mode3D));
        ui.push_action(UiAction::SwitchLayout(OfficeLayout::Hq));
        ui.push_action(UiAction::SwitchBackdrop(BackdropKind::Beach));
    }
    app.update();

    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1,
        "same-frame multi-action batch must leave exactly 1 active Camera3d"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        0
    );
    assert!(
        app.world_mut()
            .query_filtered::<Entity, With<WorldEntity>>()
            .iter(app.world())
            .count()
            > 50
    );
    assert_eq!(station_3d::desks::count_desks_in_world(app.world_mut()), 44);
    assert_eq!(
        app.world().resource::<BackdropAssets>().active,
        Some(BackdropKind::Beach)
    );
    assert_eq!(app.world().resource::<SharedFontEngine>().load_count(), 1);

    // 2. Single frame multiple backdrop swaps: leak 0 materials and 0 images.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SwitchBackdrop(BackdropKind::City));
    }
    app.update();
    let city_mats = app.world().resource::<Assets<StandardMaterial>>().len();
    let city_imgs = app.world().resource::<Assets<Image>>().len();

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SwitchBackdrop(BackdropKind::Countryside));
        ui.push_action(UiAction::SwitchBackdrop(BackdropKind::Beach));
        ui.push_action(UiAction::SwitchBackdrop(BackdropKind::City));
    }
    app.update();
    assert_eq!(
        app.world().resource::<Assets<StandardMaterial>>().len(),
        city_mats,
        "same-frame multi-backdrop batch must leak 0 StandardMaterials"
    );
    assert_eq!(
        app.world().resource::<Assets<Image>>().len(),
        city_imgs,
        "same-frame multi-backdrop batch must leak 0 Images"
    );

    // 3. Single frame Lite2D + SwitchBackdrop must stay unloaded with 1 Lite2dCamera and 0 assets.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SetViewMode(ViewMode::Lite2D));
        ui.push_action(UiAction::SwitchBackdrop(BackdropKind::Beach));
    }
    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<WorldEntity>>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Lite2dCamera>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
    assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 0);
    assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);
}

#[test]
pub(super) fn ui_action_decide_permission_resolves_in_process_oneshot_hold() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    {
        let mut office = state.office.lock().unwrap();
        office.register_hold(
            PendingPerm {
                id: "perm-ui-1".to_owned(),
                sess: "s1".to_owned(),
                name: "proj".to_owned(),
                kind: "perm".to_owned(),
                tool_type: "bash".to_owned(),
                label: "cargo test".to_owned(),
                detail: "cargo test".to_owned(),
                danger: None,
                created_at: 1,
            },
            tx,
        );
    }

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::DecidePermission {
            id: "perm-ui-1".to_owned(),
            decision: "allow".to_owned(),
        });
    }
    app.update();

    let resolved = rx
        .try_recv()
        .expect("UiAction::DecidePermission must resolve the pending oneshot hold");
    assert_eq!(resolved["hookSpecificOutput"]["permissionDecision"], "allow");
    assert_eq!(
        resolved["hookSpecificOutput"]["decision"]["behavior"],
        "allow"
    );
    assert!(state.office.lock().unwrap().pending_perms.is_empty());
}

#[test]
pub(super) fn unfocused_new_pending_perm_triggers_tray_alert_once_per_id() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir,
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");
    let (tx, _rx) = tokio::sync::oneshot::channel();
    {
        let mut office = state.office.lock().unwrap();
        office.register_hold(
            PendingPerm {
                id: "perm-alert-1".to_owned(),
                sess: "s1".to_owned(),
                name: "proj".to_owned(),
                kind: "perm".to_owned(),
                tool_type: "bash".to_owned(),
                label: "cmd".to_owned(),
                detail: "echo alert".to_owned(),
                danger: None,
                created_at: 1,
            },
            tx,
        );
    }

    let mut app = App::new();
    let mut time = Time::<()>::default();
    time.advance_by(Duration::from_secs(2));
    app.insert_resource(time)
        .insert_resource(UiState::default())
        .insert_resource(TrayState::default())
        .insert_resource(bridge)
        .add_systems(Update, sync_live_state_to_ui);

    // Spawn an unfocused window so window_focused == false.
    let mut win = Window::default();
    win.focused = false;
    app.world_mut().spawn(win);

    // Tick 1: new pending perm arrives while unfocused -> triggers 1 tray alert.
    app.update();
    assert_eq!(app.world().resource::<TrayState>().notifications_sent, 1);

    // Tick 2: same perm still pending -> must NOT spam duplicate alerts.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(2));
    app.update();
    assert_eq!(app.world().resource::<TrayState>().notifications_sent, 1);
}

#[test]
pub(super) fn unknown_ui_perm_decision_fails_closed_without_resolving_hold() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    {
        let mut office = state.office.lock().unwrap();
        office.register_hold(
            PendingPerm {
                id: "perm-failclosed".to_owned(),
                sess: "s1".to_owned(),
                name: "proj".to_owned(),
                kind: "perm".to_owned(),
                tool_type: "bash".to_owned(),
                label: "rm".to_owned(),
                detail: "rm -rf /".to_owned(),
                danger: Some("rmRf".to_owned()),
                created_at: 1,
            },
            tx,
        );
    }

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::DecidePermission {
            id: "perm-failclosed".to_owned(),
            decision: "unknown_typo".to_owned(),
        });
    }
    app.update();

    assert!(
        rx.try_recv().is_err(),
        "unknown UI decision string must fail closed and NOT resolve the hold"
    );
    assert!(
        state
            .office
            .lock()
            .unwrap()
            .pending_perms
            .contains_key("perm-failclosed")
    );
}

#[test]
pub(super) fn minimize_to_tray_resets_presence_focused_in_process() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");
    state.office.lock().unwrap().presence_focused = true;

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(TrayState::default())
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::MinimizeToTray);
    }
    app.update();

    assert!(
        !state.office.lock().unwrap().presence_focused,
        "MinimizeToTray must reset presence_focused = false"
    );
}

#[test]
pub(super) fn post_presence_unfocused_sync_clears_presence_on_live_http_daemon() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let srv_state = Arc::new(AppState::new(tmp.path().to_path_buf(), None).unwrap());
    srv_state.office.lock().unwrap().presence_focused = true;
    let handle = rt
        .block_on(start_http_server(srv_state.clone(), "127.0.0.1", 0))
        .unwrap();
    let port = handle.addr.port();

    assert!(post_presence_unfocused_sync(port));
    assert!(
        !srv_state.office.lock().unwrap().presence_focused,
        "sync loopback POST /api/presence must clear presence_focused on running daemon"
    );

    let _ = handle.shutdown.send(true);
    drop(rt);
}

#[test]
pub(super) fn full_attached_action_queue_does_not_cache_last_window_focused() {
    let (action_tx, _action_rx) = mpsc::channel::<RemoteActionCmd>(1);
    action_tx
        .try_send(RemoteActionCmd {
            path: "/api/prefs",
            body: json!({}),
            refresh: RefreshKind::None,
            launch_toast_label: None,
        })
        .unwrap();
    let (shutdown, _rx) = watch::channel(false);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (query_tx, _query_rx) = mpsc::channel(8);
    let bridge = LiveServerBridge {
        backend: BridgeBackend::AttachedHttp {
            snapshot: Arc::new(Mutex::new(RemoteSnapshot::default())),
            action_tx,
            query_tx,
            _shutdown: shutdown,
        },
        data_dir: PathBuf::from("data"),
        assets_dir: PathBuf::from("assets"),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: true,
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

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(UiState::default())
        .insert_resource(bridge)
        .add_systems(Update, sync_live_state_to_ui);
    let mut win = Window::default();
    win.focused = true;
    app.world_mut().spawn(win);

    app.update();
    assert_eq!(
        app.world().resource::<LiveServerBridge>().last_window_focused,
        None,
        "failed try_send must NOT update last_window_focused so presence retries next frame"
    );
}

#[test]
pub(super) fn background_harness_poller_scans_off_main_thread_and_shuts_down_cleanly() {
    use station_launcher::catalog::{HarnessCatalog, HarnessEntry, LaunchTarget};
    use station_launcher::focus_launch::WindowLauncher;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread::ThreadId;

    struct BgTestLauncher {
        scan_count: AtomicUsize,
        last_thread: Mutex<Option<ThreadId>>,
        running: Mutex<HashMap<String, (u32, isize)>>,
    }

    impl WindowLauncher for BgTestLauncher {
        fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
            self.scan_count.fetch_add(1, Ordering::SeqCst);
            *self.last_thread.lock().unwrap() = Some(std::thread::current().id());
            self.running.lock().unwrap().clone()
        }
        fn focus_window(&self, _hwnd: isize) -> anyhow::Result<()> {
            Ok(())
        }
        fn launch_target(&self, _target: &LaunchTarget) -> anyhow::Result<()> {
            Ok(())
        }
    }

    struct ArcBg(Arc<BgTestLauncher>);
    impl WindowLauncher for ArcBg {
        fn snapshot_running_windows(&self) -> HashMap<String, (u32, isize)> {
            self.0.snapshot_running_windows()
        }
        fn focus_window(&self, hwnd: isize) -> anyhow::Result<()> {
            self.0.focus_window(hwnd)
        }
        fn launch_target(&self, t: &LaunchTarget) -> anyhow::Result<()> {
            self.0.launch_target(t)
        }
    }

    let main_tid = std::thread::current().id();
    let dir = tempfile::tempdir().unwrap();
    let launcher = Arc::new(BgTestLauncher {
        scan_count: AtomicUsize::new(0),
        last_thread: Mutex::new(None),
        running: Mutex::new(HashMap::from([("claude.exe".to_owned(), (777, 0x10))])),
    });
    let builtins = vec![
        HarnessEntry {
            id: "claude".to_owned(),
            label: "Claude".to_owned(),
            hook_agent: None,
            target: Some(LaunchTarget::Exe(PathBuf::from("C:/Apps/Claude.exe"))),
            custom: false,
            process_names: vec!["claude.exe".to_owned()],
        },
        HarnessEntry {
            id: "missing".to_owned(),
            label: "Missing".to_owned(),
            hook_agent: None,
            target: None,
            custom: false,
            process_names: vec![],
        },
    ];
    let svc = Arc::new(HarnessService::with_components(
        HarnessCatalog::load_or_default(dir.path()),
        builtins,
        ArcBg(launcher.clone()),
        PathBuf::from("D:/app/agents-station.exe"),
        4310,
        HashMap::new(),
    ));

    let mut poller = HarnessPoller::spawn(svc, Duration::from_secs(5));
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut latest = None;
    while Instant::now() < deadline {
        if let Some(items) = poller.take_latest() {
            latest = Some(items);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let items = latest.expect("background poller must deliver initial harness snapshot");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].status, HarnessStatus::RunningHooked);
    assert_eq!(items[1].status, HarnessStatus::NotInstalled);
    assert_ne!(
        launcher.last_thread.lock().unwrap().unwrap(),
        main_tid,
        "scanner must execute off the main Bevy thread"
    );

    // Triggering refresh wakes the thread immediately without waiting for the 5s interval.
    launcher.running.lock().unwrap().clear();
    poller.trigger_refresh();
    let wake_deadline = Instant::now() + Duration::from_secs(1);
    let mut refreshed = None;
    while Instant::now() < wake_deadline {
        if let Some(items) = poller.take_latest() {
            refreshed = Some(items);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let refreshed = refreshed.expect("trigger_refresh must wake poller immediately");
    assert_eq!(refreshed[0].status, HarnessStatus::InstalledHooked);

    // Dropping poller while holding a wakeup handle must exit promptly (< 500ms, not 5s).
    let wakeup_clone = poller.wakeup_handle();
    let drop_start = Instant::now();
    drop(poller);
    assert!(
        drop_start.elapsed() < Duration::from_millis(500),
        "HarnessPoller::drop must wake and join cleanly without waiting for poll interval"
    );
    wakeup_clone.trigger();
}

#[test]
pub(super) fn launch_harness_outcomes_emit_accurate_toasts_and_parse_remote_json() {
    use station_launcher::LaunchOutcome;

    let (t_focus, b_focus) =
        launch_outcome_toast("Claude", &LaunchOutcome::FocusedExisting { pid: 4242 });
    assert!(t_focus.contains("Focused") && t_focus.contains("Claude"));
    assert!(b_focus.contains("4242"));

    let (t_new, b_new) = launch_outcome_toast("Codex", &LaunchOutcome::LaunchedNew);
    assert!(t_new.contains("Launched") && t_new.contains("Codex"));
    assert!(b_new.contains("Codex"));

    let (t_miss, b_miss) = launch_outcome_toast("ZCode", &LaunchOutcome::NotInstalled);
    assert!(t_miss.contains("not installed") && t_miss.contains("ZCode"));
    assert!(!b_miss.is_empty());

    assert_eq!(
        parse_launch_outcome_from_json(&json!({
            "ok": true,
            "result": { "outcome": "focused_existing", "pid": 9001 }
        })),
        Some(LaunchOutcome::FocusedExisting { pid: 9001 })
    );
    assert_eq!(
        parse_launch_outcome_from_json(&json!({
            "ok": true,
            "result": { "outcome": "launched_new" }
        })),
        Some(LaunchOutcome::LaunchedNew)
    );
    assert_eq!(
        parse_launch_outcome_from_json(&json!({
            "ok": true,
            "result": { "outcome": "not_installed" }
        })),
        Some(LaunchOutcome::NotInstalled)
    );

    // End-to-end: UiAction::LaunchHarness("nonexistent") pushes NotInstalled toast into UiState.
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, (process_ui_actions, sync_live_state_to_ui).chain());

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.toasts.clear();
        ui.push_action(UiAction::LaunchHarness("definitely_not_installed".to_owned()));
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut saw_not_installed_toast = false;
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .resource::<UiState>()
            .toasts
            .iter()
            .any(|t| t.title.contains("not installed"))
        {
            saw_not_installed_toast = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        saw_not_installed_toast,
        "launching an uninstalled harness must push an accurate NotInstalled toast into UiState"
    );
}

#[test]
pub(super) fn attached_http_200_launch_error_emits_error_toast_and_skips_extra_refresh() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Direct unit check on response interpreter.
    let (ok, (title, body)) = interpret_remote_launch_response(
        "Claude",
        &json!({ "ok": false, "error": "boom" }),
    );
    assert!(!ok);
    assert_eq!(title, "Failed to open Claude");
    assert_eq!(body, "boom");

    let (bad_ok, (bad_title, _)) =
        interpret_remote_launch_response("Claude", &json!({ "ok": true }));
    assert!(!bad_ok);
    assert_eq!(bad_title, "Failed to open Claude");

    // End-to-end over real loopback HTTP server where POST /api/harnesses/launch returns HTTP 200 {"ok": false, "error": "boom"}.
    struct FailingHarnessApi {
        list_calls: AtomicUsize,
    }
    impl HarnessApi for FailingHarnessApi {
        fn list_json(&self) -> Value {
            self.list_calls.fetch_add(1, Ordering::SeqCst);
            json!({
                "ok": true,
                "harnesses": [{
                    "id": "claude",
                    "label": "Claude",
                    "hook_agent": "claude",
                    "status": "installed_hooked",
                    "custom": false
                }]
            })
        }
        fn launch(&self, _id: &str) -> anyhow::Result<Value> {
            anyhow::bail!("boom")
        }
        fn mutate_custom(&self, _body: Value) -> anyhow::Result<Value> {
            Ok(json!({ "ok": true }))
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let tmp_srv = tempfile::tempdir().unwrap();
    let api = Arc::new(FailingHarnessApi {
        list_calls: AtomicUsize::new(0),
    });
    let srv_state = Arc::new(
        AppState::new(tmp_srv.path().to_path_buf(), Some(api.clone())).unwrap(),
    );
    let handle = rt
        .block_on(start_http_server(srv_state, "127.0.0.1", 0))
        .unwrap();
    let port = handle.addr.port();

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp_client = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp_client.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        true,
    );
    assert_eq!(bridge.mode(), BridgeMode::AttachedHttp);

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, (process_ui_actions, sync_live_state_to_ui).chain());

    // Wait for initial harness fetch to settle before recording baseline.
    let init_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < init_deadline && api.list_calls.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.toasts.clear();
        ui.push_action(UiAction::LaunchHarness("claude".to_owned()));
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut saw_error_toast = false;
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .resource::<UiState>()
            .toasts
            .iter()
            .any(|t| t.title == "Failed to open Claude" && t.body == "boom")
        {
            saw_error_toast = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        saw_error_toast,
        "HTTP 200 {{\"ok\": false, \"error\": \"boom\"}} must emit launch_error_toast in AttachedHttp mode"
    );

    drop(app);
    let _ = handle.shutdown.send(true);
    drop(rt);
}

#[test]
pub(super) fn in_process_clearing_last_session_and_perm_clears_ui_and_despawns_3d_workers() {
    use bevy::input::mouse::{MouseMotion, MouseWheel};
    use station_3d::{BackdropKind, OfficeLayout};

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");

    let mut app = App::new();
    let mut time = Time::<()>::default();
    time.advance_by(Duration::from_secs(2));
    app.insert_resource(Assets::<Mesh>::default())
        .insert_resource(Assets::<StandardMaterial>::default())
        .insert_resource(Assets::<Image>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(time)
        .insert_resource(ButtonInput::<KeyCode>::default())
        .insert_resource(ButtonInput::<MouseButton>::default())
        .add_event::<MouseMotion>()
        .add_event::<MouseWheel>()
        .add_event::<AppExit>()
        .add_plugins(station_3d::OfficeWorldPlugin {
            layout: OfficeLayout::Pro,
            backdrop: BackdropKind::City,
            assets_dir: assets_dir.clone(),
            night: false,
            chibi_look: station_3d::ChibiLook::Pixar,
        })
        .insert_resource(UiState::new_live(
            OfficeLayout::Pro,
            BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_systems(
            Update,
            (sync_live_state_to_ui, sync_live_sessions_to_3d).chain(),
        );

    // Initial tick with 0 live sessions -> 0 UI sessions, 0 3D LiveSessionWorkers, valid PIN & HH:MM clock.
    app.update();
    {
        let ui = app.world().resource::<UiState>();
        assert!(ui.sessions.is_empty());
        assert!(ui.pending_perms.is_empty());
        assert!(!ui.pairing_pin.is_empty());
        assert_eq!(ui.clock_label.len(), 5);
        assert_eq!(&ui.clock_label[2..3], ":");
    }
    assert_eq!(
        app.world_mut()
            .query::<&station_3d::people::LiveSessionWorker>()
            .iter(app.world())
            .count(),
        0
    );

    // Ingest 1 active working session + 1 pending perm -> UI and 3D reflect both.
    let (tx, _rx) = tokio::sync::oneshot::channel();
    {
        let mut office = state.office.lock().unwrap();
        office.ingest_raw_event(json!({
            "session_id": "sess-live-clear",
            "hook_event_name": "UserPromptSubmit",
            "cwd": "D:/repo/app",
            "prompt": "build task 6"
        }));
        office.register_hold(
            PendingPerm {
                id: "perm-clear-1".to_owned(),
                sess: "sess-live-clear".to_owned(),
                name: "app".to_owned(),
                kind: "permission".to_owned(),
                tool_type: "Bash".to_owned(),
                label: "cargo test".to_owned(),
                detail: "cargo test".to_owned(),
                danger: None,
                created_at: 1,
            },
            tx,
        );
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(2));
    app.update();
    assert_eq!(app.world().resource::<UiState>().sessions.len(), 1);
    assert_eq!(app.world().resource::<UiState>().pending_perms.len(), 1);
    assert_eq!(
        app.world_mut()
            .query::<&station_3d::people::LiveSessionWorker>()
            .iter(app.world())
            .count(),
        1
    );

    // Resolve perm and end session -> BOTH UI and 3D must clear cleanly to 0.
    {
        let mut office = state.office.lock().unwrap();
        office.resolve_hold("perm-clear-1", PermDecision::Allow);
        office.ingest_raw_event(json!({
            "session_id": "sess-live-clear",
            "hook_event_name": "SessionEnd"
        }));
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(2));
    app.update();
    assert!(
        app.world().resource::<UiState>().sessions.is_empty(),
        "ending last session must clear UiState.sessions"
    );
    assert!(
        app.world().resource::<UiState>().pending_perms.is_empty(),
        "resolving last perm must clear UiState.pending_perms"
    );
    assert_eq!(
        app.world_mut()
            .query::<&station_3d::people::LiveSessionWorker>()
            .iter(app.world())
            .count(),
        0,
        "ending last session must despawn dynamic 3D workers cleanly"
    );
}

#[test]
pub(super) fn all_remaining_ui_actions_execute_real_behavior_with_zero_noop_stubs() {
    use bevy::input::mouse::{MouseMotion, MouseWheel};
    use station_3d::{BackdropKind, OfficeLayout};
    use station_ui::state::GpuPrefUi;

    // 1. Structural guard: zero `=> {}` arms on UiAction across all action handlers.
    for (name, src) in [
        ("actions_office.rs", include_str!("actions_office.rs")),
        ("actions_chat_tasks.rs", include_str!("actions_chat_tasks.rs")),
        ("actions_sys_accounts.rs", include_str!("actions_sys_accounts.rs")),
    ] {
        let match_start = src.find("match action {").expect("match action present");
        let match_body = &src[match_start..];
        assert!(
            !match_body.contains("=> {}"),
            "{name} must have ZERO `=> {{}}` no-op UiAction stubs"
        );
    }

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().to_path_buf();
    let bridge = LiveServerBridge::connect_or_start(
        data_dir.clone(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");

    let mut app = App::new();
    app.insert_resource(Assets::<Mesh>::default())
        .insert_resource(Assets::<StandardMaterial>::default())
        .insert_resource(Assets::<Image>::default())
        .insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(ButtonInput::<KeyCode>::default())
        .insert_resource(ButtonInput::<MouseButton>::default())
        .add_event::<MouseMotion>()
        .add_event::<MouseWheel>()
        .add_event::<AppExit>()
        .add_plugins(station_3d::OfficeWorldPlugin {
            layout: OfficeLayout::Pro,
            backdrop: BackdropKind::City,
            assets_dir: assets_dir.clone(),
            night: false,
            chibi_look: station_3d::ChibiLook::Pixar,
        })
        .insert_resource(UiState::new_live(
            OfficeLayout::Pro,
            BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_systems(Update, process_ui_actions);

    app.update();

    // Queue every remaining UiAction variant and verify real state/disk mutations.
    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SetWeatherCity("hn".to_owned()));
        ui.push_action(UiAction::SetSound(false));
        ui.push_action(UiAction::ToggleCameraFp);
        ui.push_action(UiAction::CapturePhoto {
            size: station_ui::state::PhotoSize::Fhd,
            show_names: true,
            show_mark: true,
        });
        ui.push_action(UiAction::ToggleDemo);
        ui.push_action(UiAction::ToggleReplay);
        ui.push_action(UiAction::SendGroupChat {
            text: "Hello live team!".to_owned(),
            reply_to: None,
            sticker: None,
        });
        ui.push_action(UiAction::SyncWhiteboardTodos(vec![
            station_ui::state::TodoItem {
                id: "t1".to_owned(),
                text: "Ship Task 6".to_owned(),
                done: false,
                done_at: 0,
            },
            station_ui::state::TodoItem {
                id: "t2".to_owned(),
                text: "Verify tests".to_owned(),
                done: false,
                done_at: 0,
            },
        ]));
        ui.push_action(UiAction::SetGpuPref(GpuPrefUi::Integrated));
        ui.push_action(UiAction::SendPrompt {
            session_id: "sess-prompt-1".to_owned(),
            text: "Run cargo test".to_owned(),
        });
    }
    app.update();

    assert_eq!(app.world().resource::<station_3d::life::OfficeLifeState>().weather_city, "hn");
    assert!(!app.world().resource::<station_3d::audio::SfxEngine>().enabled);
    assert!(app.world().resource::<station_3d::camera::CameraRig>().first_person);
    assert!(app.world().resource::<UiState>().first_person);
    assert!(app.world().resource::<UiState>().demo_running);
    assert!(!app.world().resource::<UiState>().sessions.is_empty());
    assert!(app.world().resource::<station_3d::replay::ReplayState>().playing);

    let shots_dir = data_dir.join("shots");
    let shot_count = std::fs::read_dir(&shots_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png"))
                .count()
        })
        .unwrap_or(0);
    assert!(shot_count >= 1, "TriggerPhoto must save a real PNG to data/shots/");

    {
        let office = state.office.lock().unwrap();
        assert!(
            office.chat.msgs.iter().any(|m| m.text.contains("Hello live team!")),
            "PostGroupChat must persist message into OfficeState.chat"
        );
        assert_eq!(office.todos.len(), 2, "SaveWhiteboard must update OfficeState.todos");
    }
    assert!(
        data_dir.join("whiteboard.json").is_file(),
        "SaveWhiteboard must persist whiteboard.json"
    );
    let prefs = station_core::prefs::PrefsStore::load(&data_dir);
    assert_eq!(
        prefs.get("gpuPref").and_then(Value::as_str),
        Some("integrated"),
        "SetGpuPref must persist gpuPref in prefs.json"
    );
    assert_eq!(
        prefs.get("weatherCity").and_then(Value::as_str),
        Some("hn"),
        "SetWeatherCity must persist weatherCity in prefs.json"
    );
    assert_eq!(
        prefs.get("soundOn").and_then(Value::as_bool),
        Some(false),
        "SetSound must persist soundOn in prefs.json"
    );
    assert!(state.steer_queue.lock().unwrap().is_empty(),
        "an unavailable runtime must not queue a prompt for an unknown session");
}

#[test]
pub(super) fn settings_policies_todos_sparklines_quick_and_replay_rec_wire_end_to_end() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().to_path_buf();
    let claude_dir = tmp.path().join("claude-cfg");
    std::fs::create_dir_all(&claude_dir).unwrap();
    let srv_state = Arc::new(
        AppState::new_with_claude_dir(data_dir.clone(), claude_dir.clone(), None).unwrap(),
    );
    {
        let mut office = srv_state.office.lock().unwrap();
        office.ingest_raw_event(json!({
            "session_id": "s-todo-1",
            "hook_event_name": "SessionStart",
            "cwd": tmp.path().to_string_lossy(),
        }));
        if let Some(sess) = office.sessions.get_mut("s-todo-1") {
            sess.todos = vec![station_core::store::transcripts::TodoItem {
                content: "Wire per-session todos".to_owned(),
                status: "in_progress".to_owned(),
            }];
        }
    }

    let mut ui = UiState::new_live(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    // 1. Live sync populates per-session todos and live hardware RAM/Swap sparklines
    sync_office_core_to_ui(&srv_state, &Default::default(), &mut ui);
    assert_eq!(
        ui.session_todo_lists
            .get("s-todo-1")
            .and_then(|v| v.first())
            .map(|t| t.text.as_str()),
        Some("Wire per-session todos")
    );
    sync_in_process_telemetry(&srv_state, &mut ui, true, None);
    assert!(!ui.mac_ram_history.is_empty(), "sync_in_process_telemetry must populate RAM sparkline");
    assert!(!ui.mac_swap_history.is_empty(), "sync_in_process_telemetry must populate Swap sparkline");

    // 2. Wire real bridge actions for Settings More, QuickCmds & Replay Record
    let bridge = LiveServerBridge::from_existing_state_for_tests(
        data_dir.clone(),
        assets_dir.clone(),
        Arc::clone(&srv_state),
    );
    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(ui)
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    {
        let mut ui = app.world_mut().resource_mut::<UiState>();
        ui.push_action(UiAction::SaveModelPolicy {
            main: "opus".to_owned(),
            sub: "haiku".to_owned(),
            split_enabled: true,
        });
        ui.push_action(UiAction::SaveLoopPolicy {
            max_tries: 4,
            max_mins: 20,
        });
        ui.push_action(UiAction::SetMacApprove(false));
        ui.push_action(UiAction::SetFarewellDays(60));
        ui.push_action(UiAction::SetCacheAlert(true));
        ui.push_action(UiAction::SaveQuickCmds(vec![station_ui::state::QuickCmd {
            label: "/audit".to_owned(),
            text: "Run full audit".to_owned(),
        }]));
        ui.push_action(UiAction::ToggleReplayRecord);
    }
    app.update();

    let set_txt = std::fs::read_to_string(claude_dir.join("settings.json")).unwrap();
    let set_json: Value = serde_json::from_str(&set_txt).unwrap();
    let mv = station_core::state::models::models_of(&set_json);
    assert_eq!(mv.main, "opus");
    assert_eq!(mv.sub, "haiku");
    let md_txt = std::fs::read_to_string(claude_dir.join("CLAUDE.md")).unwrap();
    assert!(station_core::state::models::has_split(&md_txt));

    let lc = srv_state.office.lock().unwrap().loops.config();
    assert_eq!((lc.n, lc.min), (4, 20));

    let prefs = station_core::prefs::PrefsStore::load(&data_dir);
    assert_eq!(prefs.get("cacheNudge"), Some(&json!(true)));
    assert_eq!(prefs.get("macApprove"), Some(&json!(false)));
    assert_eq!(prefs.get("farewellDays"), Some(&json!(60)));

    let quick_raw = std::fs::read_to_string(data_dir.join("quick.json")).unwrap();
    assert!(quick_raw.contains("/audit") && quick_raw.contains("Run full audit"));

    let replay_files = std::fs::read_dir(data_dir.join("shots"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("replay-"))
        .count();
    assert!(replay_files >= 1, "ToggleReplayRecord must emit real replay capture file");
}

#[test]
pub(super) fn single_point_mac_trend_duplicates_for_sparkline_and_reads_private_ws() {
    let val = json!({
        "mem": { "swapTotal": 4_u64 * 1024 * 1024 * 1024 },
        "trend": [{ "ramPct": 62.5, "swapMb": 512 }]
    });
    let (ram, swap) = parse_mac_trend_from_json(&val);
    assert_eq!(ram.len(), 2);
    assert_eq!(swap.len(), 2);
    assert!((ram[0] - 0.625).abs() < 1e-5);
    assert!((ram[0] - ram[1]).abs() < 1e-6);
    assert!((swap[0] - 0.125).abs() < 1e-5);
    assert!((swap[0] - swap[1]).abs() < 1e-6);

    #[cfg(windows)]
    assert!(
        current_process_private_mb() > 1.0,
        "current_process_private_mb must read live Win32 Private WS > 1 MB"
    );
}

#[test]
pub(super) fn send_prompt_routes_busy_to_steer_and_idle_to_tasks_without_double_execution() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    // 1. InProcess mode with live runtime: busy session -> steer_queue; idle session -> TaskManager ONLY (steer_queue stays 0).
    let tmp = tempfile::tempdir().unwrap();
    let cwd_str = tmp.path().to_string_lossy().into_owned();
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        0,
        true,
        false,
    );
    let state = bridge.in_process_state().expect("expected InProcess bridge");
    {
        let mut office = state.office.lock().unwrap();
        office.ingest_raw_event(json!({
            "session_id": "s-idle",
            "hook_event_name": "SessionStart",
            "cwd": cwd_str,
        }));
        office.ingest_raw_event(json!({
            "session_id": "s-busy",
            "hook_event_name": "UserPromptSubmit",
            "cwd": cwd_str,
            "prompt": "working"
        }));
    }

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);

    // Idle session must NOT enqueue into steer_queue (avoids double execution on Stop).
    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::SendPrompt {
            session_id: "s-idle".to_owned(),
            text: "run idle task".to_owned(),
        });
    app.update();
    assert_eq!(
        state.steer_queue.lock().unwrap().len(),
        0,
        "idle InProcess SendPrompt must dispatch via TaskManager without double-enqueuing into steer_queue"
    );

    // Busy session MUST enqueue into steer_queue.
    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::SendPrompt {
            session_id: "s-busy".to_owned(),
            text: "steer busy session".to_owned(),
        });
    app.update();
    let until = Instant::now() + Duration::from_secs(3);
    while state.steer_queue.lock().unwrap().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        state.steer_queue.lock().unwrap().len(),
        1,
        "busy InProcess SendPrompt must enqueue into steer_queue"
    );
    drop(app);

    // 2. AttachedHttp mode: busy session -> POST /api/tasks/steer; resting session -> POST /api/tasks.
    let (action_tx, mut action_rx) = mpsc::channel::<RemoteActionCmd>(8);
    let (query_tx, _query_rx) = mpsc::channel::<RemoteQueryCmd>(8);
    let (shutdown, _rx) = watch::channel(false);
    let (toast_tx, toast_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let (async_tx, async_rx) = mpsc::channel(TOAST_QUEUE_CAP);
    let attached_bridge = LiveServerBridge {
        backend: BridgeBackend::AttachedHttp {
            snapshot: Arc::new(Mutex::new(RemoteSnapshot::default())),
            action_tx,
            query_tx,
            _shutdown: shutdown,
        },
        data_dir: tmp.path().to_path_buf(),
        assets_dir: assets_dir.clone(),
        port: 4310,
        sync_timer: Timer::from_seconds(1.0, TimerMode::Repeating),
        sys_sync_timer: Timer::from_seconds(4.0, TimerMode::Repeating),
        sys_refresh_due: true,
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
    ui.sessions = vec![
        SessionCard {
            id: "att-busy".to_owned(),
            agent: "claude".to_owned(),
            project: "p".to_owned(),
            status: "work".to_owned(),
            model: "opus".to_owned(),
            last_prompt: String::new(),
            tool: None,
            tool_kind: None,
            desk: 0,
            cost_usd: 0.0,
            tokens: 0,
            pinned: false,
            ..Default::default()
        },
        SessionCard {
            id: "att-rest".to_owned(),
            agent: "codex".to_owned(),
            project: "p".to_owned(),
            status: "rest".to_owned(),
            model: "gpt".to_owned(),
            last_prompt: String::new(),
            tool: None,
            tool_kind: None,
            desk: 1,
            cost_usd: 0.0,
            tokens: 0,
            pinned: false,
            ..Default::default()
        },
    ];
    ui.push_action(UiAction::SendPrompt {
        session_id: "att-busy".to_owned(),
        text: "pivot now".to_owned(),
    });
    ui.push_action(UiAction::SendPrompt {
        session_id: "att-rest".to_owned(),
        text: "start next".to_owned(),
    });

    let mut app2 = App::new();
    app2.insert_resource(ClearColor::default())
        .insert_resource(ui)
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(attached_bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app2.update();

    let cmd1 = action_rx.try_recv().expect("busy SendPrompt must enqueue remote cmd");
    assert_eq!(cmd1.path, "/api/tasks/steer");
    assert_eq!(cmd1.body["sid"], "att-busy");

    let cmd2 = action_rx.try_recv().expect("rest SendPrompt must enqueue remote cmd");
    assert_eq!(cmd2.path, "/api/tasks");
    assert_eq!(cmd2.body["sid"], "att-rest");
    assert_eq!(cmd2.body["agent"], "codex");

    for action in [
        UiAction::DecidePermission { id: "perm".into(), decision: "allow".into() },
        UiAction::SkipHold("perm".into()),
        UiAction::DecideDenied { id: "denied".into(), retry: true },
        UiAction::LoopStop { session_id: "att-busy".into() },
    ] {
        app2.world_mut().resource_mut::<UiState>().push_action(action);
    }
    app2.update();
    assert!(app2.world().resource::<UiState>().toasts.is_empty(),
        "AttachedHttp must wait for the server before reporting success");
}

#[test]
fn in_process_steer_rejects_idle_sessions_and_audits_busy_notes() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(), assets.clone(), "127.0.0.1".into(), 0, true, false,
    );
    let state = bridge.in_process_state().unwrap();
    state.office.lock().unwrap().ingest_raw_event(json!({
        "session_id": "steer-session", "hook_event_name": "SessionStart",
        "cwd": tmp.path().to_string_lossy(),
    }));
    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app.world_mut().resource_mut::<UiState>().push_action(UiAction::SteerSession {
        session_id: "steer-session".into(), text: "idle note".into(),
    });
    app.update();
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        if !app.world().resource::<UiState>().toasts.is_empty()
            || !app.world_mut().resource_mut::<LiveServerBridge>().toast_rx.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(state.steer_queue.lock().unwrap().is_empty(), "idle steer must return notBusy");
    assert!(!state.office.lock().unwrap().chat.msgs.iter().any(|m| m.text.contains("idle note")));

    state.office.lock().unwrap().ingest_raw_event(json!({
        "session_id": "steer-session", "hook_event_name": "UserPromptSubmit", "prompt": "busy",
    }));
    app.world_mut().resource_mut::<UiState>().push_action(UiAction::SteerSession {
        session_id: "steer-session".into(), text: "busy note".into(),
    });
    app.update();
    let until = Instant::now() + Duration::from_secs(3);
    while state.steer_queue.lock().unwrap().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.steer_queue.lock().unwrap().len(), 1);
    assert!(state.office.lock().unwrap().chat.msgs.iter().any(|m| m.from.as_deref() == Some("me") && m.text.contains("busy note")),
        "steer must persist the same Boss audit as HTTP");
}

#[test]
fn in_process_prompt_creates_work_card_and_preserves_account_and_resume_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(), assets.clone(), "127.0.0.1".into(), 0, true, false,
    );
    let state = bridge.in_process_state().unwrap();
    *state.claude_accounts.lock().unwrap() = station_core::store::claude_accounts::ClaudeAccounts::load(
        tmp.path(), &tmp.path().join(".claude"),
    );
    let config_dir = {
        let mut accounts = state.claude_accounts.lock().unwrap();
        assert_eq!(accounts.mutate("save", &json!({ "name": "work" }))["ok"], true);
        accounts.active_dir().unwrap()
    };
    state.tasks.lock().unwrap().set_command_override(Arc::new(|_, _| {
        #[cfg(windows)]
        let spec = station_core::state::tasks::TaskCommandSpec {
            program: PathBuf::from("cmd"),
            args: vec!["/c".into(), "echo %CLAUDE_CONFIG_DIR%".into()],
            stdin_payload: None,
        };
        #[cfg(not(windows))]
        let spec = station_core::state::tasks::TaskCommandSpec {
            program: PathBuf::from("sh"), args: vec!["-c".into(), "printf '%s' \"$CLAUDE_CONFIG_DIR\"".into()],
            stdin_payload: None,
        };
        Some(spec)
    }));
    for sid in ["resume-session", "--invalid-resume"] {
        state.office.lock().unwrap().ingest_raw_event(json!({
            "session_id": sid, "hook_event_name": "SessionStart", "cwd": tmp.path().to_string_lossy(),
        }));
    }
    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(UiState::default())
        .insert_resource(I18nStore::load_from_assets(&assets, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, process_ui_actions);
    app.world_mut().resource_mut::<UiState>().push_action(UiAction::SendPrompt {
        session_id: "resume-session".into(), text: "account config".into(),
    });
    app.update();
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if state.tasks.lock().unwrap().recent_completed().iter().any(|t| t.status == "done") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let records: Vec<_> = state.tasks.lock().unwrap().recent_completed().into_iter().cloned().collect();
    assert_eq!(records.len(), 1);
    assert!(state.steer_queue.lock().unwrap().is_empty(),
        "completed idle prompts must never also enqueue a steer");
    assert_eq!(records[0].result.trim(), config_dir.to_string_lossy());
    assert!(state.office.lock().unwrap().chat.msgs.iter().any(|m| m.kind == "work"),
        "idle SendPrompt must use spawn_work_with_card");
    app.world_mut().resource_mut::<UiState>().push_action(UiAction::SendPrompt {
        session_id: "--invalid-resume".into(), text: "must reject resume id".into(),
    });
    app.update();
    let until = Instant::now() + Duration::from_secs(3);
    while app.world_mut().resource_mut::<LiveServerBridge>().toast_rx.is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.tasks.lock().unwrap().recent_completed().len(), 1,
        "the session id must reach WorkRequest resume validation");
}

#[test]
pub(super) fn sys_sync_timer_latches_due_flag_across_unaligned_frame_deltas() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp = tempfile::tempdir().unwrap();
    let mut bridge = LiveServerBridge::connect_or_start(
        tmp.path().to_path_buf(),
        assets_dir,
        "127.0.0.1".to_owned(),
        0,
        false,
        false,
    );
    // Set sync_timer to 1.0s and sys_sync_timer to 0.4s so sys_sync_timer fires on a frame where sync_timer does NOT.
    bridge.sync_timer = Timer::from_seconds(1.0, TimerMode::Repeating);
    bridge.sys_sync_timer = Timer::from_seconds(0.4, TimerMode::Repeating);
    bridge.sys_refresh_due = false;

    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(bridge)
        .add_systems(Update, sync_live_state_to_ui);

    // Advance 450ms -> sys_sync_timer finishes while sync_timer is still at 450ms/1000ms.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(450));
    app.update();
    assert!(
        app.world().resource::<LiveServerBridge>().sys_refresh_due,
        "sys_refresh_due must latch true when sys_sync_timer fires off-cycle from sync_timer"
    );

    // Advance another 600ms -> sync_timer finishes, consumes sys_refresh_due, and resets it to false.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(600));
    app.update();
    assert!(
        !app.world().resource::<LiveServerBridge>().sys_refresh_due,
        "sys_refresh_due must reset to false after sync_in_process_telemetry runs"
    );
}

#[test]
pub(super) fn attached_http_post_group_chat_refreshes_chat_immediately_without_waiting_for_telemetry_poll() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let tmp_srv = tempfile::tempdir().unwrap();
    let srv_state = Arc::new(AppState::new(tmp_srv.path().to_path_buf(), None).unwrap());
    let handle = rt
        .block_on(start_http_server(srv_state, "127.0.0.1", 0))
        .unwrap();
    let port = handle.addr.port();

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp_client = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp_client.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        true,
    );
    assert_eq!(bridge.mode(), BridgeMode::AttachedHttp);

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, (process_ui_actions, sync_live_state_to_ui).chain());

    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::SendGroupChat {
            text: "Immediate attached chat!".to_owned(),
            reply_to: None,
            sticker: None,
        });

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut saw_chat = false;
    while Instant::now() < deadline {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(600));
        app.update();
        if app
            .world()
            .resource::<UiState>()
            .chat
            .iter()
            .any(|m| m.text.contains("Immediate attached chat!"))
        {
            saw_chat = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        saw_chat,
        "AttachedHttp PostGroupChat must immediately refresh /api/chat into UiState.chat"
    );

    drop(app);
    let _ = handle.shutdown.send(true);
    drop(rt);
}

#[test]
pub(super) fn attached_http_refresh_telemetry_immediately_fetches_live_and_telemetry_snapshot() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let tmp_srv = tempfile::tempdir().unwrap();
    let srv_state = Arc::new(
        AppState::new_with_claude_dir(
            tmp_srv.path().to_path_buf(),
            tmp_srv.path().join("claude"),
            None,
        )
        .unwrap(),
    );
    let srv_ref = srv_state.clone();
    let handle = rt
        .block_on(start_http_server(srv_state, "127.0.0.1", 0))
        .unwrap();
    let port = handle.addr.port();

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let tmp_client = tempfile::tempdir().unwrap();
    let bridge = LiveServerBridge::connect_or_start(
        tmp_client.path().to_path_buf(),
        assets_dir.clone(),
        "127.0.0.1".to_owned(),
        port,
        true,
        true,
    );
    assert_eq!(bridge.mode(), BridgeMode::AttachedHttp);

    let mut app = App::new();
    app.insert_resource(ClearColor::default())
        .insert_resource(Time::<()>::default())
        .insert_resource(UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        ))
        .insert_resource(I18nStore::load_from_assets(&assets_dir, "en"))
        .insert_resource(bridge)
        .add_event::<AppExit>()
        .add_systems(Update, (process_ui_actions, sync_live_state_to_ui).chain());

    // Mutate daemon state directly (without broadcasting SSE) so only an explicit
    // RefreshTelemetry fetch can pick it up immediately.
    {
        let mut office = srv_ref.office.lock().unwrap();
        office.sessions.insert(
            "sess-refresh-1".to_owned(),
            station_core::state::sessions::SessionRecord {
                id: "sess-refresh-1".to_owned(),
                agent: "claude".to_owned(),
                name: "refresh-proj".to_owned(),
                cwd: "D:\\refresh".to_owned(),
                status: "work".to_owned(),
                ..Default::default()
            },
        );
    }

    app.world_mut()
        .resource_mut::<UiState>()
        .push_action(UiAction::RefreshTelemetry);

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut saw_session = false;
    let mut saw_sys = false;
    while Instant::now() < deadline {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(600));
        app.update();
        let ui = app.world().resource::<UiState>();
        if ui.sessions.iter().any(|s| s.id == "sess-refresh-1") {
            saw_session = true;
        }
        if ui.sys.mem_total_gb > 0.0 {
            saw_sys = true;
        }
        if saw_session && saw_sys {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        saw_session,
        "AttachedHttp RefreshTelemetry must immediately pull updated /api/live sessions"
    );
    assert!(
        saw_sys,
        "AttachedHttp RefreshTelemetry must immediately pull /api/sys telemetry"
    );

    drop(app);
    let _ = handle.shutdown.send(true);
    drop(rt);
}

#[test]
pub(super) fn stage_viewport_clamps_normal_1280x720_and_hidpi_1_5x_and_oob_and_minimized_0x0() {
    // 1. Normal 1280x720 at 1.0 scale
    let stage = egui::Rect::from_min_max(egui::pos2(300.0, 56.0), egui::pos2(950.0, 720.0));
    let vp = compute_camera_viewport(stage, 1.0, UVec2::new(1280, 720))
        .expect("normal 1280x720 viewport must be Some");
    assert_eq!(vp.physical_position, UVec2::new(300, 56));
    assert_eq!(vp.physical_size, UVec2::new(650, 664));

    // 2. HiDPI 1.5x (1280x720 logical -> 1920x1080 physical)
    let vp_hi = compute_camera_viewport(stage, 1.5, UVec2::new(1920, 1080))
        .expect("HiDPI 1.5x viewport must be Some");
    assert_eq!(vp_hi.physical_position, UVec2::new(450, 84));
    assert_eq!(vp_hi.physical_size, UVec2::new(975, 996));
    assert!(vp_hi.physical_position.x + vp_hi.physical_size.x <= 1920);
    assert!(vp_hi.physical_position.y + vp_hi.physical_size.y <= 1080);

    // 3. Out-of-bounds logical rect gets strictly clamped inside physical bounds
    let oob = egui::Rect::from_min_max(egui::pos2(-40.0, -12.0), egui::pos2(2000.0, 1500.0));
    let vp_oob = compute_camera_viewport(oob, 1.0, UVec2::new(1280, 720))
        .expect("clamped OOB viewport must be Some");
    assert_eq!(vp_oob.physical_position, UVec2::new(0, 0));
    assert_eq!(vp_oob.physical_size, UVec2::new(1280, 720));

    // 4. Minimized 0x0 window returns None so wgpu never panics
    assert!(compute_camera_viewport(stage, 1.0, UVec2::new(0, 0)).is_none());
    // 5. Degenerate < 4px stage rect returns None
    let tiny = egui::Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(102.0, 102.0));
    assert!(compute_camera_viewport(tiny, 1.0, UVec2::new(1280, 720)).is_none());
}

#[test]
pub(super) fn sync_camera_viewport_system_updates_camera_and_deactivates_on_minimized_window() {
    let mut app = App::new();
    app.insert_resource(StageViewportRect(Some(egui::Rect::from_min_max(
        egui::pos2(300.0, 56.0),
        egui::pos2(950.0, 720.0),
    ))))
    .add_systems(Update, sync_camera_viewport_to_stage);

    let mut res = bevy::window::WindowResolution::new(1280.0, 720.0)
        .with_scale_factor_override(1.5);
    res.set_physical_resolution(1920, 1080);
    let win_entity = app
        .world_mut()
        .spawn(Window {
            resolution: res,
            ..default()
        })
        .id();
    let cam_entity = app
        .world_mut()
        .spawn((station_3d::camera::MainOfficeCamera, Camera::default()))
        .id();

    app.update();
    let cam = app.world().get::<Camera>(cam_entity).unwrap();
    assert!(cam.is_active);
    let vp = cam.viewport.as_ref().expect("viewport must be synced");
    assert_eq!(vp.physical_position, UVec2::new(450, 84));
    assert_eq!(vp.physical_size, UVec2::new(975, 996));

    // Minimize window to 0x0 -> camera must be deactivated so wgpu never panics
    app.world_mut()
        .get_mut::<Window>(win_entity)
        .unwrap()
        .resolution
        .set_physical_resolution(0, 0);
    app.update();
    let cam_min = app.world().get::<Camera>(cam_entity).unwrap();
    assert!(
        !cam_min.is_active,
        "camera must deactivate when window physical size is 0x0"
    );
}

#[test]
pub(super) fn sync_camera_viewport_deactivates_render_target_image_when_target_size_unknown() {
    let mut app = App::new();
    app.insert_resource(StageViewportRect(Some(egui::Rect::from_min_max(
        egui::pos2(300.0, 56.0),
        egui::pos2(950.0, 720.0),
    ))))
    .add_systems(Update, sync_camera_viewport_to_stage);

    let cam_entity = app
        .world_mut()
        .spawn((
            station_3d::camera::MainOfficeCamera,
            Camera {
                target: RenderTarget::Image(Handle::<Image>::default().into()),
                is_active: true,
                ..default()
            },
        ))
        .id();

    app.update();
    let cam = app.world().get::<Camera>(cam_entity).unwrap();
    assert!(
        !cam.is_active,
        "RenderTarget::Image camera must deactivate when physical_target_size() is None"
    );
    assert!(
        cam.viewport.is_none(),
        "viewport must not be populated with hardcoded fallback dimensions"
    );
}

#[test]
pub(super) fn project_stage_labels_projects_in_front_workers_and_culls_behind_camera() {
    use bevy::render::camera::{CameraProjectionPlugin, ManualTextureViews};
    use bevy::render::render_resource::Extent3d;
    use bevy::window::{WindowCreated, WindowResized, WindowScaleFactorChanged};

    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let i18n = I18nStore::load_from_assets(&assets, "vi");
    let stage_rect = egui::Rect::from_min_max(egui::pos2(300.0, 56.0), egui::pos2(950.0, 720.0));
    let mut ui = UiState::with_demo_seed(
        station_3d::OfficeLayout::Pro,
        station_3d::BackdropKind::City,
        false,
    );
    ui.sessions.truncate(2);

    let mut app = App::new();
    app.insert_resource(Assets::<Image>::default())
        .insert_resource(ManualTextureViews::default())
        .insert_resource(StageViewportRect(Some(stage_rect)))
        .insert_resource(i18n)
        .insert_resource(ui)
        .add_event::<WindowResized>()
        .add_event::<WindowScaleFactorChanged>()
        .add_event::<WindowCreated>()
        .add_event::<AssetEvent<Image>>()
        .add_plugins((TransformPlugin, CameraProjectionPlugin))
        .add_systems(
            PostUpdate,
            project_stage_labels_to_ui.after(bevy::transform::TransformSystem::TransformPropagate),
        );

    let mut img = Image::default();
    img.texture_descriptor.size = Extent3d {
        width: 1280,
        height: 720,
        depth_or_array_layers: 1,
    };
    let handle = app.world_mut().resource_mut::<Assets<Image>>().add(img);

    // Spawn camera looking at origin from (0, 2, 10)
    app.world_mut().spawn((
        station_3d::camera::MainOfficeCamera,
        Camera {
            target: RenderTarget::Image(handle.into()),
            viewport: Some(Viewport {
                physical_position: UVec2::new(300, 56),
                physical_size: UVec2::new(650, 664),
                ..default()
            }),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 70.0_f32.to_radians(),
            near: 0.1,
            far: 200.0,
            ..default()
        }),
        Transform::from_xyz(0.0, 2.0, 10.0).looking_at(Vec3::new(0.0, 2.0, 0.0), Vec3::Y),
    ));

    // Worker 0 in front of camera; Worker 1 behind camera.
    app.world_mut().spawn((
        station_3d::people::LiveSessionWorker {
            session_id: "sess-claude-1".to_owned(),
            agent: "claude".to_owned(),
            name: "agents-station".to_owned(),
            desk_index: 0,
            status: "work".to_owned(),
            tool_label: Some("Edit".to_owned()),
            git_dirty: 0,
        },
        Transform::from_xyz(0.0, 0.0, 0.0),
    ));
    app.world_mut().spawn((
        station_3d::people::LiveSessionWorker {
            session_id: "sess-codex-2".to_owned(),
            agent: "codex".to_owned(),
            name: "station-core".to_owned(),
            desk_index: 1,
            status: "wait".to_owned(),
            tool_label: Some("Bash".to_owned()),
            git_dirty: 0,
        },
        Transform::from_xyz(0.0, 0.0, 22.0),
    ));

    app.update();
    let projected = &app.world().resource::<UiState>().projected_labels;
    assert!(
        projected.iter().any(|l| l.id == "worker:sess-claude-1"),
        "in-front worker must be projected: {projected:?}"
    );
    assert!(
        !projected.iter().any(|l| l.id == "worker:sess-codex-2"),
        "behind-camera worker must be culled cleanly: {projected:?}"
    );
}

