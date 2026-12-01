#![cfg_attr(all(windows, not(debug_assertions), not(test)), windows_subsystem = "windows")]

pub mod bridge;
pub mod capture;
pub mod cli;
pub mod clip_music;
pub mod commands;
pub mod fps;
pub mod gpu;
pub mod instance;
pub mod mp4_mux;
pub mod tray;

use bevy::app::AppExit;
use bevy::pbr::{DirectionalLightShadowMap, PointLightShadowMap};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{Backends, InstanceFlags, MemoryHints, RenderCreation, WgpuSettings};
use bevy::window::{PrimaryWindow, WindowCloseRequested};
use bevy::winit::WinitWindows;
use bevy_egui::EguiPlugin;
use clap::Parser;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn validate_assets_dir(dir: &Path) -> Result<(), String> {
    if dir.join("i18n").join("en.json").is_file() && dir.join("fonts").is_dir() {
        Ok(())
    } else {
        Err(format!(
            "Agents Station could not find required assets at:\n{}\n\nPlease ensure the `assets/` folder sits next to agents-station.exe.",
            dir.display()
        ))
    }
}

fn show_fatal_startup_error(msg: &str) {
    eprintln!("{msg}");
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let wide_msg: Vec<u16> = std::ffi::OsStr::new(msg)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let wide_title: Vec<u16> = std::ffi::OsStr::new("Agents Station - Startup Failed")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide_msg.as_ptr(),
                wide_title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

fn resolve_assets_dir() -> PathBuf {
    let mut candidates = vec![commands::resolve_install_root().join("assets")];
    if let Some(exe_assets) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("assets")))
        && !candidates.contains(&exe_assets)
    {
        candidates.push(exe_assets);
    }
    #[cfg(debug_assertions)]
    {
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
        candidates.push(PathBuf::from("assets"));
    }
    for c in &candidates {
        if validate_assets_dir(c).is_ok() {
            return c.clone();
        }
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| commands::resolve_install_root().join("assets"))
}

/// Bare camera for ultra-low RAM 2D Lite mode (zero 3D meshes, lights, or textures).
fn sync_camera_rig_prefs_system(
    ui: Option<Res<station_ui::UiState>>,
    mut rig: Option<ResMut<station_3d::camera::CameraRig>>,
    mut fire_drill: Option<ResMut<station_3d::FireDrillState>>,
) {
    let Some(ui) = ui.as_deref() else {
        return;
    };
    if let Some(rig) = rig.as_deref_mut() {
        if rig.state.follow_action != ui.follow_action {
            rig.state.follow_action = ui.follow_action;
        }
        if rig.state.auto_cam_enabled != ui.auto_cam {
            rig.state.auto_cam_enabled = ui.auto_cam;
        }
    }
    if let Some(fd) = fire_drill.as_deref_mut()
        && fd.enabled != ui.quarterly_drill_on
    {
        fd.enabled = ui.quarterly_drill_on;
    }
}

fn spawn_lite_2d_camera(mut commands: Commands) {
    station_3d::camera::spawn_lite_2d_camera(&mut commands);
}

fn load_window_icon_rgba(assets_dir: &Path, size: u32) -> Option<(Vec<u8>, u32, u32)> {
    if size == 0 {
        return None;
    }
    let path = assets_dir.join("icon-512.png");
    let img = image::open(&path).ok()?;
    let resized = img.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
    Some((resized.to_rgba8().into_raw(), size, size))
}

fn rgba_to_bgra_argb(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u32>> {
    if width == 0 || height == 0 {
        return None;
    }
    let pixel_count = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    let expected_bytes = pixel_count.checked_mul(4)?;
    if rgba.len() != expected_bytes {
        return None;
    }
    Some(
        rgba.chunks_exact(4)
            .map(|px| {
                ((px[3] as u32) << 24)
                    | ((px[0] as u32) << 16)
                    | ((px[1] as u32) << 8)
                    | (px[2] as u32)
            })
            .collect(),
    )
}

#[cfg(windows)]
#[derive(Resource)]
struct WindowIconGuard(windows_sys::Win32::UI::WindowsAndMessaging::HICON);

#[cfg(windows)]
unsafe impl Send for WindowIconGuard {}
#[cfg(windows)]
unsafe impl Sync for WindowIconGuard {}

#[cfg(windows)]
impl Drop for WindowIconGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn create_hicon_from_rgba(rgba: &[u8], width: u32, height: u32) -> Option<WindowIconGuard> {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};

    let argb = rgba_to_bgra_argb(rgba, width, height)?;
    let w = i32::try_from(width).ok()?;
    let h = i32::try_from(height).ok()?;

    unsafe {
        let mut header: BITMAPV5HEADER = std::mem::zeroed();
        header.bV5Size = std::mem::size_of::<BITMAPV5HEADER>() as u32;
        header.bV5Width = w;
        header.bV5Height = -h;
        header.bV5Planes = 1;
        header.bV5BitCount = 32;
        header.bV5Compression = BI_BITFIELDS;
        header.bV5RedMask = 0x00FF_0000;
        header.bV5GreenMask = 0x0000_FF00;
        header.bV5BlueMask = 0x0000_00FF;
        header.bV5AlphaMask = 0xFF00_0000;

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hdc = GetDC(std::ptr::null_mut());
        let color_bmp = CreateDIBSection(
            hdc,
            (&header as *const BITMAPV5HEADER).cast::<BITMAPINFO>(),
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        ReleaseDC(std::ptr::null_mut(), hdc);
        if color_bmp.is_null() || bits.is_null() {
            if !color_bmp.is_null() {
                DeleteObject(color_bmp);
            }
            return None;
        }

        std::ptr::copy_nonoverlapping(argb.as_ptr(), bits.cast::<u32>(), argb.len());

        let mask_bmp = CreateBitmap(w, h, 1, 1, std::ptr::null());
        if mask_bmp.is_null() {
            DeleteObject(color_bmp);
            return None;
        }

        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&info);
        DeleteObject(color_bmp);
        DeleteObject(mask_bmp);

        (!hicon.is_null()).then_some(WindowIconGuard(hicon))
    }
}

#[cfg(windows)]
fn find_primary_hwnd_on_current_thread(
    expected_title: &str,
) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetWindowTextW, IsWindowVisible,
    };

    struct Search<'a> {
        expected_title: &'a str,
        exact_match: HWND,
        fallback_visible: HWND,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = unsafe { &mut *(lparam as *mut Search<'_>) };
        let mut buf = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title == state.expected_title {
                state.exact_match = hwnd;
                return 0;
            }
        }
        if state.fallback_visible.is_null() && unsafe { IsWindowVisible(hwnd) } != 0 {
            state.fallback_visible = hwnd;
        }
        1
    }

    let mut search = Search {
        expected_title,
        exact_match: std::ptr::null_mut(),
        fallback_visible: std::ptr::null_mut(),
    };
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(enum_cb),
            (&mut search as *mut Search<'_>) as LPARAM,
        );
    }
    let hwnd = if !search.exact_match.is_null() {
        search.exact_match
    } else {
        search.fallback_visible
    };
    (!hwnd.is_null()).then_some(hwnd)
}

fn set_primary_window_icon_system(
    mut commands: Commands,
    primary_window: Query<(Entity, &Window), With<PrimaryWindow>>,
    winit_windows: Option<NonSend<WinitWindows>>,
) {
    let Ok((ent, win)) = primary_window.single() else {
        return;
    };
    let Some(_winit_win) = winit_windows.as_deref().and_then(|ww| ww.get_window(ent)) else {
        return;
    };
    let Some((rgba, width, height)) = load_window_icon_rgba(&resolve_assets_dir(), 64) else {
        return;
    };

    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, SendMessageW, WM_SETICON,
        };
        if let Some(hwnd) = find_primary_hwnd_on_current_thread(&win.title)
            && let Some(guard) = create_hicon_from_rgba(&rgba, width, height)
        {
            unsafe {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, guard.0 as isize);
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, guard.0 as isize);
            }
            commands.insert_resource(guard);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (&mut commands, &win.title, &rgba, width, height);
    }
}

/// Frames `--capture-scene pro-country` and `--capture-scene pro-beach` wide enough to showcase
/// both the Pro office and the surrounding 1:1 exterior landmarks (river/bridge/gate/buffalo/kites
/// or curved shoreline/surf waves/palms/basket boats/fishing boats/huts/lighthouse).
fn frame_scenic_backdrop_camera(
    mut rig: Option<ResMut<station_3d::camera::CameraRig>>,
    mut cam_q: Query<(&mut Transform, &mut Projection), With<station_3d::camera::MainOfficeCamera>>,
) {
    let Some(rig) = rig.as_deref_mut() else {
        return;
    };
    rig.target = Vec3::new(-3.0, 0.4, -4.0);
    rig.viewport_height = 24.0;
    rig.max_height = 72.0;
    if let Ok((mut tf, mut proj)) = cam_q.single_mut() {
        *tf = rig.compute_transform();
        *proj = rig.projection();
    }
}

/// Frames the `--capture-scene street-shops` camera directly onto the nearest walk-in Vietnamese
/// shop row, sidewalk props, and street traffic from an unobstructed 3/4 street angle.
fn frame_street_shops_camera(
    mut rig: Option<ResMut<station_3d::camera::CameraRig>>,
    shops: Query<&station_3d::street::shops_walkin::WalkInShopRoom>,
) {
    let Some(rig) = rig.as_deref_mut() else {
        return;
    };
    let mut rooms: Vec<(Vec3, Vec3)> = shops.iter().map(|s| (s.doorway, s.dir_out)).collect();
    if rooms.is_empty() {
        return;
    }
    rooms.sort_by(|a, b| {
        a.0.distance_squared(Vec3::new(3.0, 0.0, 0.7))
            .partial_cmp(&b.0.distance_squared(Vec3::new(3.0, 0.0, 0.7)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let anchor = rooms[0].0;
    let dir_out = rooms[0].1;
    // Average nearby walk-in shops sharing this street corridor so 2–3 adjacent shops fill the frame
    let mut sum = anchor;
    let mut count = 1.0_f32;
    for &(pos, dout) in rooms.iter().skip(1) {
        if dout.dot(dir_out) > 0.5 && pos.distance(anchor) < 16.0 {
            sum += pos;
            count += 1.0;
        }
    }
    let focus = sum / count;
    rig.target = Vec3::new(focus.x - 1.5, 1.45, focus.z - 2.0);
    // Look from outward +X/+Z side so multiple walk-in shops, interiors, and vehicles face the camera cleanly
    rig.yaw = if dir_out.x > 0.5 { 0.96 } else { 0.56 };
    rig.pitch = 0.42;
    rig.distance = 28.0;
    rig.viewport_height = 17.5;
}

fn handle_window_close_requests(
    mut close_events: EventReader<WindowCloseRequested>,
    worker_mode: Res<bridge::GuiWorkerMode>,
    ui: Option<Res<station_ui::UiState>>,
    bridge: Option<Res<bridge::LiveServerBridge>>,
    mut app_exit: EventWriter<AppExit>,
) {
    if close_events.read().next().is_none() {
        return;
    }
    if let Some(b) = bridge.as_deref() {
        b.notify_presence_unfocused();
    }
    let close_to_tray = ui.as_ref().map(|u| u.auto_close_tray).unwrap_or(true);
    if worker_mode.0 {
        if close_to_tray {
            let _ = tray::notify_parent_in_tray(true);
        } else {
            let _ = tray::request_parent_quit();
        }
    }
    app_exit.write(AppExit::Success);
}

fn resolve_effective_gpu_pref(cli: &cli::Cli) -> cli::GpuPreference {
    if cli.gpu != cli::GpuPreference::Auto {
        return cli.gpu;
    }
    let data_dir = commands::resolve_runtime_data_dir();
    let prefs = station_core::prefs::PrefsStore::load(&data_dir);
    match prefs.get("gpuPref").and_then(|v| v.as_str()) {
        Some("integrated") => cli::GpuPreference::Integrated,
        Some("discrete") => cli::GpuPreference::Discrete,
        _ => cli::GpuPreference::Auto,
    }
}

pub fn initial_window_size(cli: &cli::Cli) -> (f32, f32) {
    if cli.panel || cli.capture_scene.as_deref() == Some("panel") {
        (420.0, 640.0)
    } else {
        (1280.0, 720.0)
    }
}

fn is_lite_or_panel(cli: &cli::Cli) -> bool {
    cli.lite
        || cli.panel
        || matches!(
            cli.capture_scene.as_deref(),
            Some("lite-2d" | "lite-2d-vi" | "panel")
        )
}

fn build_default_plugins(cli: &cli::Cli) -> bevy::app::PluginGroupBuilder {
    let lite = is_lite_or_panel(cli);
    let default_backend = if lite {
        Backends::DX12
    } else {
        Backends::VULKAN
    };
    let effective_gpu = resolve_effective_gpu_pref(cli);
    let (win_w, win_h) = initial_window_size(cli);
    let builder = DefaultPlugins
        .set(bevy::app::TaskPoolPlugin {
            task_pool_options: bevy::app::TaskPoolOptions::with_num_threads(if lite { 2 } else { 4 }),
        })
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: "Agents Station".to_owned(),
                resolution: (win_w, win_h).into(),
                ..default()
            }),
            close_when_requested: false,
            ..default()
        })
        .set(RenderPlugin {
            render_creation: RenderCreation::Automatic(WgpuSettings {
                backends: Some(Backends::from_env().unwrap_or(default_backend)),
                power_preference: gpu::wgpu_power_preference(effective_gpu),
                memory_hints: MemoryHints::MemoryUsage,
                instance_flags: InstanceFlags::empty(),
                ..default()
            }),
            ..default()
        });
    if lite {
        // Drop PBR shader pipelines in --lite/--panel to keep Private WS well under 110 MB;
        // switching 2D Lite -> 3D signals TrayDaemon (`WM_APP_SWITCH_3D`) to spawn the 3D worker.
        builder.disable::<bevy::pbr::PbrPlugin>()
    } else {
        builder
    }
}

fn build_gui_app(cli: &cli::Cli) -> App {
    let mut app = App::new();
    let capture_mode = cli.capture_scene.is_some();
    let is_lite_2d = is_lite_or_panel(cli);
    app.add_plugins(build_default_plugins(cli));
    if !is_lite_2d {
        let initial_shadow_size = {
            let data_dir = commands::resolve_runtime_data_dir();
            let prefs = station_core::prefs::PrefsStore::load(&data_dir);
            station_3d::QualityTier::from_pref_str(prefs.quality())
                .resolve(station_3d::AdapterClass::Integrated, 8192)
                .profile()
                .shadow_map_size
        };
        app.add_plugins(MeshPickingPlugin)
            .insert_resource(DirectionalLightShadowMap {
                size: initial_shadow_size,
            })
            .insert_resource(PointLightShadowMap { size: 128 });
    }
    app.add_plugins(EguiPlugin {
        enable_multipass_for_primary_context: true,
    })
    .add_plugins(fps::AdaptiveFpsPlugin { capture_mode })
    .add_plugins(tray::TrayPlugin)
    .insert_resource(bridge::GuiWorkerMode(cli.gui_worker))
    .add_systems(Update, handle_window_close_requests);
    if !capture_mode {
        app.add_systems(Startup, set_primary_window_icon_system);
    }
    app.add_systems(
        PostUpdate,
        (
            bridge::sync_camera_viewport_to_stage
                .after(bevy_egui::EguiPostUpdateSet::EndPass)
                .before(bevy::render::camera::CameraUpdateSystem)
                .run_if(resource_exists::<station_ui::StageViewportRect>),
            bridge::project_stage_labels_to_ui
                .after(bevy::render::camera::CameraUpdateSystem)
                .after(bevy::transform::TransformSystem::TransformPropagate)
                .run_if(
                    resource_exists::<station_ui::StageViewportRect>
                        .and(resource_exists::<station_ui::UiState>)
                        .and(resource_exists::<station_ui::I18nStore>),
                ),
        ),
    );

    let assets_dir = resolve_assets_dir();
    let scene = cli.capture_scene.as_deref();

    match scene {
        Some("smoke") => {
            app.add_plugins(station_3d::SmokeScenePlugin)
                .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("chibi-closeup") => {
            app.add_plugins(station_3d::ChibiCloseupPlugin)
                .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("lite-2d" | "lite-2d-vi") => {
            let mut ui_state = station_ui::UiState::with_demo_seed(
                station_3d::OfficeLayout::Pro,
                station_3d::BackdropKind::City,
                false,
            );
            ui_state.view_mode = station_ui::ViewMode::Lite2D;
            ui_state.sys.private_mb = 78.0;
            let initial_lang = cli.lang.clone().unwrap_or_else(|| {
                if scene == Some("lite-2d-vi") {
                    "vi".to_owned()
                } else {
                    "en".to_owned()
                }
            });
            app.insert_resource(ClearColor(Color::srgb(0.06, 0.075, 0.105)))
                .add_systems(Startup, spawn_lite_2d_camera)
                .add_plugins(station_ui::StationUiPlugin {
                    assets_dir,
                    initial_state: ui_state,
                    initial_lang,
                });
        }
        Some("panel") => {
            let mut ui_state = station_ui::UiState::with_demo_seed(
                station_3d::OfficeLayout::Pro,
                station_3d::BackdropKind::City,
                false,
            );
            ui_state.view_mode = station_ui::ViewMode::PanelCompact;
            ui_state.sys.private_mb = 74.0;
            let initial_lang = cli.lang.clone().unwrap_or_else(|| "en".to_owned());
            app.insert_resource(ClearColor(Color::srgb(0.06, 0.075, 0.105)))
                .add_systems(Startup, spawn_lite_2d_camera)
                .add_plugins(station_ui::StationUiPlugin {
                    assets_dir,
                    initial_state: ui_state,
                    initial_lang,
                });
        }
        Some("hud-pro" | "hud-pro-vi" | "timeline-gantt" | "settings-4tab") => {
            let mut ui_state = station_ui::UiState::with_demo_seed(
                station_3d::OfficeLayout::Pro,
                station_3d::BackdropKind::City,
                false,
            );
            if scene == Some("timeline-gantt") {
                ui_state.active_drawer = station_ui::ActiveDrawer::Timeline;
                let base_ms: i64 = 1_700_000_000_000;
                ui_state.timeline = station_ui::state::TimelineDrawerState {
                    range: station_ui::state::TimelineRange::OneHour,
                    loading: false,
                    loaded_range: Some(station_ui::state::TimelineRange::OneHour),
                    window_start_ms: base_ms,
                    window_end_ms: base_ms + 3_600_000,
                    work_ms: 1_920_000,
                    wait_ms: 360_000,
                    turn_ms: 240_000,
                    prompts: 9,
                    spans: vec![
                        station_ui::state::TimelineSpanRow {
                            session_id: "sess-claude-1".to_owned(),
                            parent_session_id: None,
                            project: "agents-station".to_owned(),
                            agent: "claude".to_owned(),
                            tool: "Plan parity".to_owned(),
                            kind: "think".to_owned(),
                            start_ms: base_ms + 120_000,
                            end_ms: base_ms + 480_000,
                        },
                        station_ui::state::TimelineSpanRow {
                            session_id: "sess-claude-1".to_owned(),
                            parent_session_id: None,
                            project: "agents-station".to_owned(),
                            agent: "claude".to_owned(),
                            tool: "topbar.rs".to_owned(),
                            kind: "edit".to_owned(),
                            start_ms: base_ms + 500_000,
                            end_ms: base_ms + 1_380_000,
                        },
                        station_ui::state::TimelineSpanRow {
                            session_id: "sess-claude-1".to_owned(),
                            parent_session_id: None,
                            project: "agents-station".to_owned(),
                            agent: "claude".to_owned(),
                            tool: "cargo test -p station-ui".to_owned(),
                            kind: "shell".to_owned(),
                            start_ms: base_ms + 1_420_000,
                            end_ms: base_ms + 2_100_000,
                        },
                        station_ui::state::TimelineSpanRow {
                            session_id: "sub-ui-1".to_owned(),
                            parent_session_id: Some("sess-claude-1".to_owned()),
                            project: "shell-inspector".to_owned(),
                            agent: "claude".to_owned(),
                            tool: "Read shell/mod.rs".to_owned(),
                            kind: "read".to_owned(),
                            start_ms: base_ms + 620_000,
                            end_ms: base_ms + 1_260_000,
                        },
                        station_ui::state::TimelineSpanRow {
                            session_id: "sess-codex-2".to_owned(),
                            parent_session_id: None,
                            project: "station-core".to_owned(),
                            agent: "codex".to_owned(),
                            tool: "Approve run".to_owned(),
                            kind: "wait".to_owned(),
                            start_ms: base_ms + 1_750_000,
                            end_ms: base_ms + 2_110_000,
                        },
                        station_ui::state::TimelineSpanRow {
                            session_id: "sess-codex-2".to_owned(),
                            parent_session_id: None,
                            project: "station-core".to_owned(),
                            agent: "codex".to_owned(),
                            tool: "Your turn".to_owned(),
                            kind: "turn".to_owned(),
                            start_ms: base_ms + 2_160_000,
                            end_ms: base_ms + 2_400_000,
                        },
                    ],
                    error: None,
                };
            } else if scene == Some("settings-4tab") {
                ui_state.open_popover = Some(station_ui::state::TopBarPopover::Settings);
                ui_state.settings_tab = 2;
            }
            let initial_lang = cli.lang.clone().unwrap_or_else(|| {
                if scene == Some("hud-pro-vi") {
                    "vi".to_owned()
                } else {
                    "en".to_owned()
                }
            });
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Pro,
                backdrop: station_3d::BackdropKind::City,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_plugins(station_ui::StationUiPlugin {
                assets_dir,
                initial_state: ui_state,
                initial_lang,
            });
        }
        Some("cozy") => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Cozy,
                backdrop: station_3d::BackdropKind::City,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("hq") => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Hq,
                backdrop: station_3d::BackdropKind::City,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("pro-country") => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Pro,
                backdrop: station_3d::BackdropKind::Countryside,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_systems(PostStartup, frame_scenic_backdrop_camera)
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("pro-beach") => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Pro,
                backdrop: station_3d::BackdropKind::Beach,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_systems(PostStartup, frame_scenic_backdrop_camera)
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("pro-night") => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Pro,
                backdrop: station_3d::BackdropKind::City,
                assets_dir: assets_dir.clone(),
                night: true,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some("street-shops") => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Pro,
                backdrop: station_3d::BackdropKind::City,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_systems(PostStartup, frame_street_shops_camera)
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        Some(_) => {
            app.add_plugins(station_3d::OfficeWorldPlugin {
                layout: station_3d::OfficeLayout::Pro,
                backdrop: station_3d::BackdropKind::City,
                assets_dir: assets_dir.clone(),
                night: false,
                chibi_look: station_3d::ChibiLook::Pixar,
            })
            .add_plugins(station_ui::SmokeHudPlugin { assets_dir });
        }
        None => {
            let data_dir = commands::resolve_runtime_data_dir();
            let prefs = station_core::prefs::PrefsStore::load(&data_dir);
            let initial_lang = cli
                .lang
                .clone()
                .unwrap_or_else(|| prefs.lang().to_owned());
            let mut ui_state = station_ui::UiState::new_live(
                station_3d::OfficeLayout::Pro,
                station_3d::BackdropKind::City,
                false,
            );
            ui_state.server_port = cli.port;
            let claude_dir = station_core::config::resolve_claude_dir(
                std::env::var("CLAUDE_CONFIG_DIR").ok().as_deref(),
            );
            let initial_city_code =
                hydrate_ui_state_from_disk(&mut ui_state, &prefs, &data_dir, &claude_dir);
            let initial_sound = ui_state.sound_on;
            let initial_sfx_volume = ui_state.sfx_volume;
            let initial_holiday_decor = ui_state.holiday_decor;
            let initial_quarterly_drill = ui_state.quarterly_drill_on;
            let initial_city = initial_city_code;
            let initial_quality = ui_state.quality_tier;
            let initial_layout = ui_state.layout;
            let initial_backdrop = ui_state.backdrop;
            let initial_night = ui_state.night;
            let initial_chibi_look = ui_state.chibi_look;
            if is_lite_2d {
                ui_state.view_mode = if cli.panel {
                    station_ui::ViewMode::PanelCompact
                } else {
                    station_ui::ViewMode::Lite2D
                };
                app.insert_resource(station_3d::audio::SfxEngine::default())
                    .insert_resource(station_3d::life::OfficeLifeState::default())
                    .insert_resource(station_3d::demo::DemoSimState::default())
                    .insert_resource(station_3d::replay::ReplayState::default())
                    .add_event::<station_3d::interact::PropActivated>()
                    .add_event::<station_3d::interact::WorkerSelected>()
                    .insert_resource(ClearColor(Color::srgb(0.06, 0.075, 0.105)))
                    .add_systems(Startup, spawn_lite_2d_camera);
            } else {
                app.add_plugins(station_3d::OfficeWorldPlugin {
                    layout: initial_layout,
                    backdrop: initial_backdrop,
                    assets_dir: assets_dir.clone(),
                    night: initial_night,
                    chibi_look: initial_chibi_look,
                });
                app.world_mut()
                    .resource_mut::<station_3d::OfficeQualityState>()
                    .set_tier(initial_quality);
                app.world_mut()
                    .resource_mut::<station_3d::FireDrillState>()
                    .enabled = initial_quarterly_drill;
                app.add_systems(Update, sync_camera_rig_prefs_system);
            }
            {
                let mut sfx = app
                    .world_mut()
                    .resource_mut::<station_3d::audio::SfxEngine>();
                sfx.enabled = initial_sound;
                sfx.volume = initial_sfx_volume;
            }
            {
                let mut life = app
                    .world_mut()
                    .resource_mut::<station_3d::life::OfficeLifeState>();
                life.weather_city = initial_city;
                if !initial_holiday_decor {
                    life.season = station_3d::life::SeasonTheme::Normal;
                }
            }
            app.add_plugins(station_ui::StationUiPlugin {
                assets_dir: assets_dir.clone(),
                initial_state: ui_state,
                initial_lang,
            })
            .add_plugins(bridge::LiveServerBridgePlugin {
                data_dir,
                assets_dir,
                host: cli.host.clone(),
                port: cli.port,
                start_http: true,
            });
        }
    }

    if let Some(scene_name) = &cli.capture_scene {
        let out_path = cli
            .out
            .clone()
            .unwrap_or_else(|| PathBuf::from(format!("artifacts/{scene_name}.png")));
        app.add_plugins(capture::CapturePlugin {
            out_path,
            settle_frames: 6,
        });
    }

    app
}

fn hydrate_ui_state_from_disk(
    ui_state: &mut station_ui::UiState,
    prefs: &station_core::prefs::PrefsStore,
    data_dir: &std::path::Path,
    claude_dir: &std::path::Path,
) -> String {
    ui_state.quality_tier = station_3d::QualityTier::from_pref_str(prefs.quality());
    if let Some(g) = prefs.get("gpuPref").and_then(|v| v.as_str()) {
        ui_state.gpu_pref = station_ui::state::GpuPrefUi::from_pref_str(g);
    }
    if let Some(l) = prefs.get("layout").and_then(|v| v.as_str()) {
        ui_state.layout = match l {
            "cozy" => station_3d::OfficeLayout::Cozy,
            "hq" => station_3d::OfficeLayout::Hq,
            _ => station_3d::OfficeLayout::Pro,
        };
    }
    if let Some(b) = prefs.get("backdrop").and_then(|v| v.as_str()) {
        ui_state.backdrop = match b {
            "countryside" => station_3d::BackdropKind::Countryside,
            "beach" => station_3d::BackdropKind::Beach,
            _ => station_3d::BackdropKind::City,
        };
    }
    if let Some(look) = prefs.get("chibiLook").and_then(|v| v.as_str()) {
        ui_state.chibi_look = match look {
            "toy" => station_3d::ChibiLook::Toy,
            _ => station_3d::ChibiLook::Pixar,
        };
    }
    if let Some(tm) = prefs.get("timeMode").and_then(|v| v.as_str()) {
        match tm {
            "day" => {
                ui_state.time_mode_override = Some(false);
                ui_state.night = false;
            }
            "night" => {
                ui_state.time_mode_override = Some(true);
                ui_state.night = true;
            }
            _ => {
                use chrono::Timelike;
                ui_state.time_mode_override = None;
                let h = chrono::Local::now().hour();
                ui_state.night = !(6..18).contains(&h);
            }
        }
    } else if let Some(n) = prefs.get("night").and_then(|v| v.as_bool()) {
        ui_state.night = n;
    }
    if let Some(s) = prefs.get("soundOn").and_then(|v| v.as_bool()) {
        ui_state.sound_on = s;
    }
    if let Some(vol) = prefs.get("sfxVolume").and_then(|v| v.as_f64()) {
        ui_state.sfx_volume = (vol as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = prefs.get("holidayDecor").and_then(|v| v.as_bool()) {
        ui_state.holiday_decor = v;
    }
    if let Some(v) = prefs.get("followAction").and_then(|v| v.as_bool()) {
        ui_state.follow_action = v;
    }
    if let Some(v) = prefs.get("zoneChips").and_then(|v| v.as_bool()) {
        ui_state.show_zone_chips = v;
    }
    if let Some(v) = prefs.get("autoCam").and_then(|v| v.as_bool()) {
        ui_state.auto_cam = v;
    }
    if let Some(v) = prefs.get("toolToasts").and_then(|v| v.as_bool()) {
        ui_state.show_tool_toasts = v;
    }
    if let Some(v) = prefs.get("streamerMode").and_then(|v| v.as_bool()) {
        ui_state.streamer_mode = v;
    }
    if let Some(v) = prefs.get("closeToTray").and_then(|v| v.as_bool()) {
        ui_state.auto_close_tray = v;
    }
    if let Some(v) = prefs.get("promptCoach").and_then(|v| v.as_bool()) {
        ui_state.prompt_coach_on = v;
    }
    if let Some(v) = prefs.get("quarterlyDrill").and_then(|v| v.as_bool()) {
        ui_state.quarterly_drill_on = v;
    }
    if let Some(v) = prefs.get("notifyPerm").and_then(|v| v.as_bool()) {
        ui_state.notify_perm = v;
    }
    ui_state.mac_approve_on = prefs
        .get("macApprove")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    ui_state.cache_alert_on = prefs
        .get("cacheNudge")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if let Some(days) = prefs.get("farewellDays").and_then(|v| v.as_u64()) {
        ui_state.farewell_days = days as u16;
    }
    if let Some(lp) = prefs.get("loopPolicy").and_then(|v| v.as_object()) {
        let cfg = station_core::state::loops::LoopConfig {
            on: lp.get("on").and_then(|v| v.as_bool()).unwrap_or(true),
            n: lp
                .get("n")
                .or_else(|| lp.get("tries"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(ui_state.loop_max_tries as u32),
            min: lp
                .get("min")
                .or_else(|| lp.get("mins"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(ui_state.loop_max_mins as u32),
        }
        .normalized();
        ui_state.loop_max_tries = cfg.n as u8;
        ui_state.loop_max_mins = cfg.min as u16;
    }

    let (initial_city_code, initial_city_display) = station_3d::life::weather_city_display(
        prefs
            .get("weatherCity")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    ui_state.weather_city = initial_city_display;

    if let Ok(raw) = std::fs::read_to_string(data_dir.join("whiteboard.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        if let Some(text) = val.get("text").and_then(|v| v.as_str()) {
            ui_state.whiteboard_text = text.to_owned();
        }
        if let Some(arr) = val.get("todos").and_then(|v| v.as_array()) {
            ui_state.session_todos = arr
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    let text = t.get("text").and_then(|v| v.as_str())?.trim();
                    if text.is_empty() {
                        return None;
                    }
                    let id = t
                        .get("id")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("td-init-{i}"));
                    let done = t.get("done").and_then(|v| v.as_bool()).unwrap_or(false);
                    let done_at = t.get("doneAt").and_then(|v| v.as_u64()).unwrap_or(0);
                    Some(station_ui::state::TodoItem {
                        id,
                        text: text.to_owned(),
                        done,
                        done_at,
                    })
                })
                .collect();
        }
    }

    if let Ok(raw) = std::fs::read_to_string(data_dir.join("quick.json"))
        && let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&raw)
    {
        let parsed: Vec<station_ui::state::QuickCmd> = arr
            .into_iter()
            .filter_map(|item| {
                let label = item.get("label").and_then(|v| v.as_str())?.trim();
                let text = item
                    .get("prompt")
                    .or_else(|| item.get("text"))
                    .and_then(|v| v.as_str())?
                    .trim();
                (!label.is_empty() && !text.is_empty()).then(|| station_ui::state::QuickCmd {
                    label: label.to_owned(),
                    text: text.to_owned(),
                })
            })
            .collect();
        if !parsed.is_empty() {
            ui_state.chat_quick_cmds = parsed;
        }
    }

    if let Ok(raw_set) = std::fs::read_to_string(claude_dir.join("settings.json"))
        && let Ok(cfg) = if raw_set.trim().is_empty() {
            Ok(serde_json::json!({}))
        } else {
            serde_json::from_str::<serde_json::Value>(&raw_set)
        }
    {
        let view = station_core::state::models::models_of(&cfg);
        ui_state.model_policy_main = view.main;
        ui_state.model_policy_sub = view.sub;
    }
    if let Ok(raw_md) = std::fs::read_to_string(claude_dir.join("CLAUDE.md")) {
        ui_state.model_policy_split = station_core::state::models::has_split(&raw_md);
    }

    initial_city_code
}

struct ParentHttpGuard {
    state: Arc<station_core::http::AppState>,
    shutdown: tokio::sync::watch::Sender<bool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for ParentHttpGuard {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

enum ParentHttpStartup {
    Started(ParentHttpGuard),
    AttachedExternal,
    BindFailed(String),
}

fn start_parent_http_if_needed(cli: &cli::Cli) -> ParentHttpStartup {
    if bridge::probe_local_health(cli.port) {
        return ParentHttpStartup::AttachedExternal;
    }
    start_parent_http_in(cli, commands::resolve_runtime_data_dir())
}

fn start_parent_http_in(cli: &cli::Cli, data_dir: PathBuf) -> ParentHttpStartup {
    let bin_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agents-station.exe"));
    let harnesses: Arc<dyn station_core::http::HarnessApi> =
        Arc::new(station_launcher::HarnessService::new_win32(
            data_dir.clone(),
            bin_path,
            cli.port,
        ));
    let state = match station_core::http::AppState::new(data_dir, Some(harnesses)) {
        Ok(state) => Arc::new(state),
        Err(error) => {
            return ParentHttpStartup::BindFailed(format!(
                "HTTP state initialization failed: {error}"
            ));
        }
    };
    let state_guard = state.clone();
    let host = if cli.lan {
        "0.0.0.0".to_owned()
    } else {
        cli.host.clone()
    };
    let port = cli.port;
    let start_tunnel = cli.tunnel;
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);

    let thread = match std::thread::Builder::new()
        .name("station-parent-http".to_owned())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(error) => {
                    let _ =
                        ready_tx.send(Err(format!("HTTP runtime initialization failed: {error}")));
                    return;
                }
            };
            rt.block_on(async move {
                match station_core::http::start_http_server(state.clone(), &host, port).await {
                    Ok(handle) => {
                        if start_tunnel {
                            let st = state.clone();
                            tokio::spawn(async move {
                                let _ = st.tunnel.start(st.clone()).await;
                            });
                        }
                        let _ = ready_tx.send(Ok(()));
                        while !*shutdown_rx.borrow() {
                            if shutdown_rx.changed().await.is_err() {
                                break;
                            }
                        }
                        let _ = handle.shutdown.send(true);
                        let _ = state.flush_all();
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(format!(
                            "Could not start HTTP server on {host}:{port}: {error}"
                        )));
                    }
                }
            });
        }) {
        Ok(thread) => thread,
        Err(error) => {
            return ParentHttpStartup::BindFailed(format!("HTTP thread startup failed: {error}"));
        }
    };

    let ready = ready_rx
        .recv_timeout(Duration::from_secs(3))
        .unwrap_or_else(|error| Err(format!("HTTP startup did not complete: {error}")));
    if let Err(error) = ready {
        let _ = shutdown_tx.send(true);
        let _ = thread.join();
        ParentHttpStartup::BindFailed(error)
    } else {
        ParentHttpStartup::Started(ParentHttpGuard {
            state: state_guard,
            shutdown: shutdown_tx,
            thread: Some(thread),
        })
    }
}

/// Runs the lightweight parent process hosting `:4310` HTTP daemon (or attaching to an
/// existing external service) + persistent Win32 `TrayDaemon` (<= 45 MB Private WS),
/// spawning `--gui-worker` on demand for the Bevy window.
fn run_tray_parent(cli: &cli::Cli) -> anyhow::Result<()> {
    if let Err(msg) = validate_assets_dir(&resolve_assets_dir()) {
        show_fatal_startup_error(&msg);
        anyhow::bail!("{msg}");
    }
    let Some(_lock) = instance::InstanceLock::try_acquire(instance::GUI_MUTEX_NAME)? else {
        let _ = instance::signal_show_event(instance::SHOW_EVENT_NAME);
        return Ok(());
    };

    let _http_guard = match start_parent_http_if_needed(cli) {
        ParentHttpStartup::Started(guard) => Some(guard),
        ParentHttpStartup::AttachedExternal => None,
        ParentHttpStartup::BindFailed(error) => {
            show_fatal_startup_error(&error);
            anyhow::bail!("{error}");
        }
    };

    let worker_cfg = tray::TrayWorkerConfig {
        host: cli.host.clone(),
        port: cli.port,
        gpu: cli.gpu,
        default_lite: cli.lite,
        lang: cli.lang.clone(),
    };
    let mut daemon = tray::TrayDaemon::new(cli.port, worker_cfg)?;
    if let Some(guard) = &_http_guard {
        let st = guard.state.clone();
        daemon.set_on_worker_hidden(Arc::new(move || {
            st.office
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .presence_focused = false;
        }));
    }
    let hwnd_raw = daemon.hwnd_raw();

    let stop_listener = Arc::new(AtomicBool::new(false));
    let show_thread = match instance::ShowEventListener::create(instance::SHOW_EVENT_NAME) {
        Ok(listener) => {
            let stop_bg = stop_listener.clone();
            std::thread::Builder::new()
                .name("station-show-event".to_owned())
                .spawn(move || {
                    while !stop_bg.load(Ordering::Relaxed) {
                        if listener.wait_timeout(200) && !stop_bg.load(Ordering::Relaxed) {
                            let _ = tray::post_show_gui(hwnd_raw);
                        }
                    }
                })
                .ok()
        }
        Err(_) => None,
    };

    // 3s /api/live poller: posts WM_APP_NOTIFY_TRAY balloons and updates tray icon badge while in tray.
    // Uses `/api/live` (NOT `/api/panel`) so polling does not spoof `bar_last_seen_ms`.
    let panel_poller = {
        let stop_bg = stop_listener.clone();
        let port = cli.port;
        let data_dir = commands::resolve_runtime_data_dir();
        let worker_pid = daemon.worker_pid_handle();
        let http_state = _http_guard.as_ref().map(|g| g.state.clone());
        std::thread::Builder::new()
            .name("station-tray-panel-poller".to_owned())
            .spawn(move || {
                use std::sync::atomic::Ordering;
                let mut seen_perms: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                let mut last_badge: Option<usize> = None;
                while !stop_bg.load(Ordering::Relaxed) {
                    for _ in 0..12 {
                        if stop_bg.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    if let Some(body) = fetch_local_live_json(port)
                        && let Some(perms) = body.get("perms").and_then(|v| v.as_array())
                    {
                        let count = perms.len();
                        if last_badge != Some(count) {
                            let _ = tray::update_tray_badge(hwnd_raw, count);
                            last_badge = Some(count);
                        }
                        let notify_perm = station_core::prefs::PrefsStore::load(&data_dir)
                            .get("notifyPerm")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true);
                        let pid = worker_pid.load(Ordering::Relaxed);
                        let gui_focused = pid != 0
                            && (tray::is_pid_foreground(pid)
                                || http_state.as_ref().is_some_and(|st| {
                                    st.office
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .is_presence_focused_at(
                                            station_core::state::sessions::now_ms(),
                                        )
                                }));
                        let mut live_ids = std::collections::HashSet::with_capacity(count);
                        for p in perms {
                            if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
                                live_ids.insert(id.to_owned());
                                if seen_perms.insert(id.to_owned()) && notify_perm && !gui_focused {
                                    let kind = p
                                        .get("kind")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("perm");
                                    let _ = tray::notify_tray_hwnd_hold_alert(hwnd_raw, kind);
                                }
                            }
                        }
                        seen_perms.retain(|id| live_ids.contains(id));
                    }
                }
            })
            .ok()
    };

    if !cli.no_open {
        daemon.spawn_initial_worker();
    }
    daemon.run_message_loop();

    stop_listener.store(true, Ordering::Relaxed);
    let _ = instance::signal_show_event(instance::SHOW_EVENT_NAME);
    if let Some(handle) = show_thread {
        let _ = handle.join();
    }
    if let Some(handle) = panel_poller {
        let _ = handle.join();
    }
    daemon.cleanup();
    // `_http_guard` drops here: shuts down HTTP listener and runs `state.flush_all()`.
    Ok(())
}

fn fetch_local_live_json(port: u16) -> Option<serde_json::Value> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let req = format!(
        "GET /api/live HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.take(256 * 1024).read_to_end(&mut raw).ok()?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    serde_json::from_slice(&raw[split + 4..]).ok()
}

#[cfg(any(all(windows, not(debug_assertions), not(test)), test))]
fn should_attach_console_for_cli(cli: &cli::Cli) -> bool {
    if cli.gui_worker {
        return false;
    }
    cli.capture_scene.is_some() || !matches!(cli.command, None | Some(cli::Command::Gui))
}

#[cfg(all(windows, not(debug_assertions), not(test)))]
fn attach_parent_console_if_detached() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let err = GetStdHandle(STD_ERROR_HANDLE);
        let out_missing = out.is_null() || out == INVALID_HANDLE_VALUE;
        let err_missing = err.is_null() || err == INVALID_HANDLE_VALUE;
        if out_missing && err_missing {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() -> anyhow::Result<()> {
    let cli = match cli::Cli::try_parse() {
        Ok(cli) => {
            #[cfg(all(windows, not(debug_assertions), not(test)))]
            if should_attach_console_for_cli(&cli) {
                attach_parent_console_if_detached();
            }
            cli
        }
        Err(err) => {
            #[cfg(all(windows, not(debug_assertions), not(test)))]
            attach_parent_console_if_detached();
            err.exit();
        }
    };
    let is_gui = matches!(cli.command, None | Some(cli::Command::Gui))
        && cli.capture_scene.is_none();

    if is_gui && !cli.gui_worker && !cli.panel {
        return run_tray_parent(&cli);
    }

    if cli.capture_scene.is_some() || is_gui {
        let assets_dir = resolve_assets_dir();
        if let Err(msg) = validate_assets_dir(&assets_dir) {
            if is_gui {
                show_fatal_startup_error(&msg);
            } else {
                eprintln!("{msg}");
            }
            anyhow::bail!("{msg}");
        }
        if cli.capture_scene.as_deref() == Some("timelapse-mp4") {
            let out_path = cli
                .out
                .clone()
                .unwrap_or_else(|| PathBuf::from("artifacts/timelapse-1080p.mp4"));
            return bridge::export_headless_timelapse_mp4(
                &out_path,
                station_ui::state::ClipShape::Square,
                true,
                6,
                90,
                &assets_dir,
            );
        }
        let mut app = build_gui_app(&cli);
        app.run();
        return Ok(());
    }

    let data_dir = commands::resolve_runtime_data_dir();
    let bin_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agents-station.exe"));
    let harnesses: Arc<dyn station_core::http::HarnessApi> =
        Arc::new(station_launcher::HarnessService::new_win32(
            data_dir,
            bin_path,
            cli.port,
        ));
    commands::run_cli_command(&cli, Some(harnesses))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::app::AppExit;
    use bevy::window::WindowCloseRequested;

    #[test]
    fn parent_http_startup_distinguishes_started_and_attached_external() {
        let tmp = tempfile::tempdir().unwrap();
        let reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = reservation.local_addr().unwrap().port();
        drop(reservation);
        let cli = cli::Cli::parse_from(["agents-station", "--port", &port.to_string()]);

        let guard = match start_parent_http_in(&cli, tmp.path().to_path_buf()) {
            ParentHttpStartup::Started(guard) => guard,
            ParentHttpStartup::BindFailed(error) => panic!("startup failed: {error}"),
            ParentHttpStartup::AttachedExternal => panic!("expected a newly owned HTTP server"),
        };
        assert!(bridge::probe_local_health(port));
        assert!(matches!(
            start_parent_http_if_needed(&cli),
            ParentHttpStartup::AttachedExternal
        ));
        drop(guard);
        assert!(!bridge::probe_local_health(port));
    }

    #[test]
    fn parent_http_startup_reports_bind_failure_with_address() {
        let tmp = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let cli = cli::Cli::parse_from(["agents-station", "--port", &port.to_string()]);

        let ParentHttpStartup::BindFailed(error) =
            start_parent_http_in(&cli, tmp.path().to_path_buf())
        else {
            panic!("an unrelated listener must fail parent HTTP startup");
        };
        assert!(error.contains(&format!("127.0.0.1:{port}")), "{error}");
    }

    #[test]
    fn parent_http_startup_reports_state_initialization_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let blocking_file = tmp.path().join("blocked-data");
        std::fs::write(&blocking_file, b"file").unwrap();
        let cli = cli::Cli::parse_from(["agents-station", "--port", "0"]);

        let ParentHttpStartup::BindFailed(error) = start_parent_http_in(&cli, blocking_file) else {
            panic!("invalid storage must fail parent HTTP startup");
        };
        assert!(error.contains("state initialization failed"), "{error}");
    }

    #[test]
    fn worker_window_close_with_close_to_tray_exits_only_worker_cleanly() {
        let mut app = App::new();
        let mut ui = station_ui::UiState::default();
        ui.auto_close_tray = true;
        app.add_event::<WindowCloseRequested>()
            .add_event::<AppExit>()
            .insert_resource(bridge::GuiWorkerMode(true))
            .insert_resource(ui)
            .add_systems(Update, handle_window_close_requests);

        app.world_mut()
            .send_event(WindowCloseRequested {
                window: Entity::PLACEHOLDER,
            });
        app.update();

        let exits = app.world().resource::<Events<AppExit>>();
        let mut reader = exits.get_cursor();
        let emitted: Vec<&AppExit> = reader.read(exits).collect();
        assert_eq!(emitted.len(), 1);
        assert!(matches!(emitted[0], AppExit::Success));
    }

    #[test]
    fn lite_and_panel_disable_pbr_plugin_for_low_ram_while_3d_enables_it() {
        let lite_cli = cli::Cli::parse_from(["agents-station", "--lite"]);
        assert!(
            !build_default_plugins(&lite_cli).enabled::<bevy::pbr::PbrPlugin>(),
            "PbrPlugin must be disabled in --lite to stay under the 110 MB Private WS ceiling"
        );
        let panel_cli = cli::Cli::parse_from(["agents-station", "--panel"]);
        assert!(
            !build_default_plugins(&panel_cli).enabled::<bevy::pbr::PbrPlugin>(),
            "PbrPlugin must be disabled in --panel to stay under the 110 MB Private WS ceiling"
        );
        let full_cli = cli::Cli::parse_from(["agents-station"]);
        assert!(
            build_default_plugins(&full_cli).enabled::<bevy::pbr::PbrPlugin>(),
            "PbrPlugin must be enabled in 3D mode"
        );
    }

    #[test]
    fn panel_flag_selects_420x640_compact_window_and_lite_backend() {
        let panel_cli = cli::Cli::parse_from(["agents-station", "--panel"]);
        assert_eq!(initial_window_size(&panel_cli), (420.0, 640.0));
        assert!(is_lite_or_panel(&panel_cli));

        let full_cli = cli::Cli::parse_from(["agents-station"]);
        assert_eq!(initial_window_size(&full_cli), (1280.0, 720.0));
        assert!(!is_lite_or_panel(&full_cli));
    }

    #[test]
    fn hydrate_ui_state_restores_streamer_prefs_quick_cmds_and_model_policy() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path();
        let claude_dir = tmp.path().join("claude");
        std::fs::create_dir_all(&claude_dir).unwrap();

        std::fs::write(
            data_dir.join("prefs.json"),
            r#"{
                "streamerMode": true,
                "closeToTray": false,
                "promptCoach": false,
                "quarterlyDrill": false,
                "notifyPerm": false,
                "macApprove": false,
                "cacheNudge": true,
                "farewellDays": 90,
                "quality": "low",
                "layout": "hq",
                "backdrop": "beach",
                "chibiLook": "toy",
                "timeMode": "night",
                "holidayDecor": false,
                "followAction": true,
                "zoneChips": false,
                "autoCam": true,
                "toolToasts": true,
                "sfxVolume": 0.35,
                "loopPolicy": { "on": true, "n": 5, "min": 30 }
            }"#,
        )
        .unwrap();
        std::fs::write(
            data_dir.join("quick.json"),
            r#"[{ "label": "/ship", "prompt": "git status" }]"#,
        )
        .unwrap();
        std::fs::write(
            claude_dir.join("settings.json"),
            r#"{ "model": "sonnet", "env": { "CLAUDE_CODE_SUBAGENT_MODEL": "haiku" } }"#,
        )
        .unwrap();
        let claude_md = station_core::state::models::with_split(
            "",
            true,
            station_core::state::models::DEFAULT_SPLIT_NOTE,
        );
        std::fs::write(claude_dir.join("CLAUDE.md"), claude_md).unwrap();

        let prefs = station_core::prefs::PrefsStore::load(data_dir);
        let mut ui = station_ui::UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        hydrate_ui_state_from_disk(&mut ui, &prefs, data_dir, &claude_dir);

        assert!(ui.streamer_mode);
        assert!(!ui.auto_close_tray);
        assert!(!ui.prompt_coach_on);
        assert!(!ui.quarterly_drill_on);
        assert!(!ui.notify_perm);
        assert!(!ui.mac_approve_on);
        assert!(ui.cache_alert_on);
        assert_eq!(ui.farewell_days, 90);
        assert_eq!(ui.quality_tier, station_3d::QualityTier::Low);
        assert_eq!(ui.layout, station_3d::OfficeLayout::Hq);
        assert_eq!(ui.backdrop, station_3d::BackdropKind::Beach);
        assert_eq!(ui.chibi_look, station_3d::ChibiLook::Toy);
        assert_eq!(ui.time_mode_override, Some(true));
        assert!(ui.night);
        assert!(!ui.holiday_decor);
        assert!(ui.follow_action);
        assert!(!ui.show_zone_chips);
        assert!(ui.auto_cam);
        assert!(ui.show_tool_toasts);
        assert!((ui.sfx_volume - 0.35).abs() < 1e-4);
        assert_eq!(ui.loop_max_tries, 5);
        assert_eq!(ui.loop_max_mins, 30);
        assert_eq!(ui.chat_quick_cmds.len(), 1);
        assert_eq!(ui.chat_quick_cmds[0].label, "/ship");
        assert_eq!(ui.chat_quick_cmds[0].text, "git status");
        assert_eq!(ui.model_policy_main, "sonnet");
        assert_eq!(ui.model_policy_sub, "haiku");
        assert!(ui.model_policy_split);
    }

    #[test]
    fn toggle_night_updates_time_mode_so_restart_preserves_night() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().to_path_buf();
        let claude_dir = tmp.path().join("claude");
        std::fs::create_dir_all(&claude_dir).unwrap();
        {
            let mut prefs = station_core::prefs::PrefsStore::load(&data_dir);
            prefs.set("timeMode", Some(serde_json::json!("day"))).unwrap();
        }
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bridge = bridge::LiveServerBridge::connect_or_start(
            data_dir.clone(),
            assets_dir.clone(),
            "127.0.0.1".to_owned(),
            0,
            false,
            false,
        );
        let mut ui = station_ui::UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        ui.push_action(station_ui::UiAction::ToggleNight(true));

        let mut app = App::new();
        app.insert_resource(ui)
            .insert_resource(station_ui::I18nStore::load_from_assets(&assets_dir, "en"))
            .insert_resource(bridge)
            .insert_resource(ClearColor::default())
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<Image>::default())
            .add_event::<AppExit>();
        bridge::add_ui_action_system(&mut app);
        app.update();

        let reloaded_prefs = station_core::prefs::PrefsStore::load(&data_dir);
        let mut reloaded_ui = station_ui::UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        hydrate_ui_state_from_disk(&mut reloaded_ui, &reloaded_prefs, &data_dir, &claude_dir);
        assert!(
            reloaded_ui.night,
            "ToggleNight(true) must update persisted timeMode so restart preserves night mode"
        );
    }

    #[test]
    fn fire_drill_disabled_persists_after_sync_system_post_rebuild() {
        let spec = station_3d::LayoutSpec::for_layout(station_3d::OfficeLayout::Pro);
        let mut ui = station_ui::UiState::new_live(
            station_3d::OfficeLayout::Pro,
            station_3d::BackdropKind::City,
            false,
        );
        ui.quarterly_drill_on = false;

        let mut app = App::new();
        app.insert_resource(ui)
            .insert_resource(station_3d::camera::CameraRig::from_layout(&spec))
            .insert_resource(station_3d::FireDrillState::default())
            .add_systems(Update, sync_camera_rig_prefs_system);
        app.update();

        assert!(
            !app.world().resource::<station_3d::FireDrillState>().enabled,
            "sync_camera_rig_prefs_system must mirror ui.quarterly_drill_on=false into FireDrillState after rebuild"
        );
    }

    #[test]
    fn validate_assets_dir_requires_en_i18n_and_fonts_dir() {
        let empty = tempfile::tempdir().unwrap();
        assert!(validate_assets_dir(empty.path()).is_err());

        std::fs::create_dir_all(empty.path().join("fonts")).unwrap();
        assert!(
            validate_assets_dir(empty.path()).is_err(),
            "missing i18n/en.json must fail validation"
        );

        let repo_assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        assert!(validate_assets_dir(&repo_assets).is_ok());
    }

    #[test]
    fn cli_invocation_detection_separates_cli_from_gui_and_worker() {
        use clap::Parser;
        let parse_attach = |args: &[&str]| {
            let argv = std::iter::once("agents-station").chain(args.iter().copied());
            cli::Cli::try_parse_from(argv).map(|c| should_attach_console_for_cli(&c))
        };
        assert_eq!(parse_attach(&[]).unwrap(), false);
        assert_eq!(parse_attach(&["--gui-worker", "--lite"]).unwrap(), false);
        assert_eq!(parse_attach(&["--panel"]).unwrap(), false);
        assert_eq!(parse_attach(&["gui"]).unwrap(), false);
        assert_eq!(parse_attach(&["doctor"]).unwrap(), true);
        assert_eq!(parse_attach(&["--port", "4311", "hooks", "status"]).unwrap(), true);
        assert_eq!(parse_attach(&["--capture-scene", "smoke"]).unwrap(), true);
        assert_eq!(parse_attach(&["status-line"]).unwrap(), true);
        assert!(parse_attach(&["--help"]).is_err());
        assert!(parse_attach(&["-V"]).is_err());
        assert!(parse_attach(&["gui", "--help"]).is_err());
    }

    #[allow(dead_code)]
    #[path = "../../build.rs"]
    mod build_script;

    #[test]
    fn ico_builder_writes_valid_png_compressed_icondir_and_entry() {
        let mut fake_png = b"\x89PNG\r\n\x1a\n".to_vec();
        fake_png.extend_from_slice(b"chunk-payload-bytes");

        let ico = build_script::build_ico_bytes(&fake_png).expect("valid PNG should pack into ICO");
        assert_eq!(ico.len(), 22 + fake_png.len());
        assert_eq!(&ico[0..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!(&ico[6..14], &[0, 0, 0, 0, 1, 0, 32, 0]);
        assert_eq!(&ico[14..18], &(fake_png.len() as u32).to_le_bytes());
        assert_eq!(&ico[18..22], &22u32.to_le_bytes());
        assert_eq!(&ico[22..], fake_png.as_slice());

        assert!(build_script::build_ico_bytes(&[]).is_err());
        assert!(build_script::build_ico_bytes(b"not-a-png").is_err());
    }

    #[test]
    fn rc_script_defines_icon_and_versioninfo_fields() {
        let rc = build_script::build_rc_script("app.ico");
        for expected in [
            "1 ICON \"app.ico\"",
            "1 VERSIONINFO",
            "FILEVERSION 0,1,0,0",
            "PRODUCTVERSION 0,1,0,0",
            "BLOCK \"StringFileInfo\"",
            "BLOCK \"040904b0\"",
            "\"ProductName\"",
            "\"Agents Station\"",
            "\"FileDescription\"",
            "\"Agents Station — Native Multi-Agent Office\"",
            "\"FileVersion\"",
            "\"0.1.0\"",
            "\"LegalCopyright\"",
            "\"MIT\"",
            "BLOCK \"VarFileInfo\"",
            "\"Translation\", 0x0409, 1200",
        ] {
            assert!(rc.contains(expected), "missing `{expected}` in rc script:\n{rc}");
        }
    }

    #[test]
    fn load_window_icon_rgba_resizes_repo_icon_to_64x64_and_packs_bgra() {
        let repo_assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let (rgba, w, h) =
            load_window_icon_rgba(&repo_assets, 64).expect("assets/icon-512.png should load");
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert!(rgba.chunks_exact(4).any(|px| px[3] > 0));

        let packed = rgba_to_bgra_argb(&rgba, w, h).expect("RGBA pixels should pack to ARGB u32");
        assert_eq!(packed.len(), 64 * 64);

        let sample = rgba_to_bgra_argb(&[0x11, 0x22, 0x33, 0xAA], 1, 1).unwrap();
        assert_eq!(sample, vec![0xAA_11_22_33]);
        assert!(rgba_to_bgra_argb(&[0u8; 3], 1, 1).is_none());

        let missing = tempfile::tempdir().unwrap();
        assert!(load_window_icon_rgba(missing.path(), 64).is_none());

        #[cfg(windows)]
        {
            let guard = create_hicon_from_rgba(&rgba, w, h)
                .expect("CreateIconIndirect should produce valid HICON from 64x64 RGBA8");
            assert!(!guard.0.is_null());
            drop(guard);
        }
    }
}
