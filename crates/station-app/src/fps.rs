use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowFocused, WindowOccluded};
use bevy::winit::{UpdateMode, WinitSettings, WinitWindows};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FpsActivityInputs {
    pub focused: bool,
    pub minimized: bool,
    pub occluded: bool,
    pub hidden_to_tray: bool,
    pub first_person: bool,
    pub camera_moving: bool,
    pub actors_walking: bool,
    pub replay_or_clip: bool,
    pub unfocused_secs: f32,
    pub reduce_motion: bool,
}

/// Exact motion-aware FPS governor matching Oracle `src/office/core/loop.js:frameGap`:
/// 0 (minimized/occluded/tray) | 60 (FP or camera moving) | 30 (actors/replay/clip) |
/// 20 (focused idle) | 8 (unfocused <120s) | 2 (unfocused >=120s).
pub fn target_fps(state: FpsActivityInputs) -> u32 {
    if state.minimized || state.occluded || state.hidden_to_tray {
        return 0;
    }
    if !state.focused {
        return if state.unfocused_secs >= 120.0 { 2 } else { 8 };
    }
    if state.first_person || state.camera_moving {
        return 60;
    }
    if state.actors_walking || state.replay_or_clip {
        return 30;
    }
    20
}

/// Checks OS accessibility preference (`SPI_GETCLIENTAREAANIMATION` on Windows).
pub fn os_prefers_reduced_motion() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut animations_enabled: i32 = 1;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&raw mut animations_enabled).cast(),
                0,
            )
        };
        return ok != 0 && animations_enabled == 0;
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[derive(Resource, Debug, Clone)]
pub struct AdaptiveFpsState {
    pub focused: bool,
    pub minimized: bool,
    pub occluded: bool,
    pub hidden_to_tray: bool,
    pub capture_mode: bool,
    pub first_person: bool,
    pub camera_moving: bool,
    pub actors_walking: bool,
    pub replay_or_clip: bool,
    pub unfocused_secs: f32,
    pub input_hold_secs: f32,
    pub reduce_motion: bool,
}

impl Default for AdaptiveFpsState {
    fn default() -> Self {
        Self {
            focused: true,
            minimized: false,
            occluded: false,
            hidden_to_tray: false,
            capture_mode: false,
            first_person: false,
            camera_moving: false,
            actors_walking: false,
            replay_or_clip: false,
            unfocused_secs: 0.0,
            input_hold_secs: 0.0,
            reduce_motion: os_prefers_reduced_motion(),
        }
    }
}

impl AdaptiveFpsState {
    pub fn as_inputs(&self) -> FpsActivityInputs {
        FpsActivityInputs {
            focused: self.focused,
            minimized: self.minimized,
            occluded: self.occluded,
            hidden_to_tray: self.hidden_to_tray,
            first_person: self.first_person,
            camera_moving: self.camera_moving || self.input_hold_secs > 0.0,
            actors_walking: self.actors_walking,
            replay_or_clip: self.replay_or_clip,
            unfocused_secs: self.unfocused_secs,
            reduce_motion: self.reduce_motion,
        }
    }
}

pub struct AdaptiveFpsPlugin {
    pub capture_mode: bool,
}

impl Plugin for AdaptiveFpsPlugin {
    fn build(&self, app: &mut App) {
        let initial_winit = if self.capture_mode {
            WinitSettings::game()
        } else {
            WinitSettings {
                focused_mode: UpdateMode::reactive(Duration::from_millis(50)), // 20 fps focused idle
                unfocused_mode: UpdateMode::reactive_low_power(Duration::from_millis(125)), // 8 fps unfocused
            }
        };
        app.init_resource::<Events<WindowFocused>>()
            .init_resource::<Events<WindowOccluded>>()
            .insert_resource(AdaptiveFpsState {
                capture_mode: self.capture_mode,
                ..Default::default()
            })
            .insert_resource(initial_winit)
            .add_systems(Update, sync_adaptive_fps_system);
    }
}

fn mode_for_fps(fps: u32, focused: bool) -> UpdateMode {
    let dur = match fps {
        0 => Duration::from_millis(500),
        2 => Duration::from_millis(500),
        8 => Duration::from_millis(125),
        20 => Duration::from_millis(50),
        30 => Duration::from_millis(33),
        _ => Duration::from_millis(16),
    };
    if !focused || fps == 0 {
        UpdateMode::reactive_low_power(dur)
    } else {
        UpdateMode::reactive(dur)
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_adaptive_fps_system(
    time: Option<Res<Time>>,
    mut focus_events: EventReader<WindowFocused>,
    mut occluded_events: EventReader<WindowOccluded>,
    primary_window: Query<(Entity, &Window), With<PrimaryWindow>>,
    winit_windows: Option<NonSend<WinitWindows>>,
    walkers: Query<&station_3d::NavWalker>,
    fp: Option<Res<station_3d::FirstPersonController>>,
    replay: Option<Res<station_3d::ReplayState>>,
    mut rig: Option<ResMut<station_3d::camera::CameraRig>>,
    mut fps_state: ResMut<AdaptiveFpsState>,
    mut winit: ResMut<WinitSettings>,
    mut ui: Option<ResMut<station_ui::UiState>>,
) {
    if fps_state.capture_mode {
        return;
    }
    let dt = time.as_deref().map(Time::delta_secs).unwrap_or(0.0).min(0.5);
    let prev_fps = target_fps(fps_state.as_inputs());

    for ev in focus_events.read() {
        fps_state.focused = ev.focused;
        if ev.focused {
            fps_state.unfocused_secs = 0.0;
        }
    }
    for ev in occluded_events.read() {
        fps_state.occluded = ev.occluded;
    }
    if let Ok((ent, win)) = primary_window.single() {
        let winit_min = winit_windows
            .as_deref()
            .and_then(|ww| ww.get_window(ent))
            .and_then(|w| w.is_minimized())
            .unwrap_or(false);
        fps_state.minimized = winit_min
            || !win.visible
            || win.resolution.physical_width() == 0
            || win.resolution.physical_height() == 0;
    }

    if fps_state.focused {
        fps_state.unfocused_secs = 0.0;
        if fps_state.input_hold_secs > 0.0 {
            fps_state.input_hold_secs = (fps_state.input_hold_secs - dt).max(0.0);
        }
    } else {
        fps_state.unfocused_secs += dt;
    }

    if let Some(fp_res) = fp.as_deref() {
        fps_state.first_person = fp_res.active;
    }
    if let Some(rig_mut) = rig.as_deref_mut() {
        rig_mut.state.reduce_motion = fps_state.reduce_motion;
    }
    fps_state.actors_walking = walkers.iter().any(|w| w.is_walking());
    fps_state.replay_or_clip = replay.as_deref().is_some_and(|r| r.active && r.playing)
        || ui.as_deref().is_some_and(|u| u.timelapse_recording);

    let next_fps = target_fps(fps_state.as_inputs());
    let ui_fps_diff = ui.as_ref().is_some_and(|u| u.target_fps != next_fps);
    if !fps_state.is_changed() && next_fps == prev_fps && !ui_fps_diff {
        return;
    }

    if fps_state.hidden_to_tray {
        winit.focused_mode = UpdateMode::reactive_low_power(Duration::from_secs(5));
        winit.unfocused_mode = UpdateMode::reactive_low_power(Duration::from_secs(5));
    } else {
        winit.focused_mode = mode_for_fps(next_fps, true);
        winit.unfocused_mode = mode_for_fps(next_fps.min(8), false);
    }
    if let Some(u) = ui.as_mut() {
        u.target_fps = next_fps;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_governor_steps_60_30_20_8_2_0_by_motion_and_focus() {
        assert_eq!(
            target_fps(FpsActivityInputs {
                minimized: true,
                ..Default::default()
            }),
            0
        );
        assert_eq!(
            target_fps(FpsActivityInputs {
                focused: true,
                camera_moving: true,
                ..Default::default()
            }),
            60
        );
        assert_eq!(
            target_fps(FpsActivityInputs {
                focused: true,
                actors_walking: true,
                ..Default::default()
            }),
            30
        );
        assert_eq!(
            target_fps(FpsActivityInputs {
                focused: true,
                ..Default::default()
            }),
            20
        );
        assert_eq!(
            target_fps(FpsActivityInputs {
                focused: false,
                unfocused_secs: 15.0,
                ..Default::default()
            }),
            8
        );
        assert_eq!(
            target_fps(FpsActivityInputs {
                focused: false,
                unfocused_secs: 130.0,
                ..Default::default()
            }),
            2
        );
        let _ = os_prefers_reduced_motion();
    }

    #[test]
    fn adaptive_fps_transitions_20_60_30_8_to_0_on_tray() {
        let mut app = App::new();
        app.add_event::<WindowFocused>()
            .insert_resource(station_ui::UiState::default())
            .add_plugins(AdaptiveFpsPlugin {
                capture_mode: false,
            });

        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 20);

        app.world_mut().resource_mut::<AdaptiveFpsState>().camera_moving = true;
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 60);

        let walker_ent = {
            let mut walker =
                station_3d::NavWalker::idle_at(0.0, false, station_3d::chibi::WorkerAnim::Work);
            walker.set_path(
                vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)],
                0.0,
                false,
                station_3d::chibi::WorkerAnim::Work,
            );
            let e = app.world_mut().spawn(walker).id();
            app.world_mut().resource_mut::<AdaptiveFpsState>().camera_moving = false;
            e
        };
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 30);
        app.world_mut().despawn(walker_ent);

        app.world_mut().resource_mut::<AdaptiveFpsState>().focused = false;
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 8);

        app.world_mut()
            .resource_mut::<AdaptiveFpsState>()
            .hidden_to_tray = true;
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 0);
    }

    #[test]
    fn adaptive_fps_drops_to_zero_and_500ms_idle_when_minimized_or_occluded() {
        use bevy::window::{PrimaryWindow, WindowOccluded, WindowResolution};

        let mut app = App::new();
        app.add_event::<WindowFocused>()
            .add_event::<WindowOccluded>()
            .insert_resource(station_ui::UiState::default())
            .add_plugins(AdaptiveFpsPlugin {
                capture_mode: false,
            });

        let win_ent = app
            .world_mut()
            .spawn((
                PrimaryWindow,
                Window {
                    resolution: WindowResolution::new(1280.0, 720.0),
                    ..default()
                },
            ))
            .id();

        app.world_mut().resource_mut::<AdaptiveFpsState>().camera_moving = true;
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 60);

        app.world_mut()
            .entity_mut(win_ent)
            .get_mut::<Window>()
            .unwrap()
            .resolution = WindowResolution::new(0.0, 0.0);
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 0);
        assert_eq!(
            app.world().resource::<WinitSettings>().focused_mode,
            UpdateMode::reactive_low_power(Duration::from_millis(500))
        );

        app.world_mut()
            .entity_mut(win_ent)
            .get_mut::<Window>()
            .unwrap()
            .resolution = WindowResolution::new(1280.0, 720.0);
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 60);

        app.world_mut().send_event(WindowOccluded {
            window: win_ent,
            occluded: true,
        });
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 0);

        app.world_mut().send_event(WindowOccluded {
            window: win_ent,
            occluded: false,
        });
        app.update();
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 60);
    }

    #[test]
    fn adaptive_fps_clears_actors_walking_when_no_walkers_and_boosts_timelapse() {
        let mut app = App::new();
        app.add_event::<WindowFocused>()
            .insert_resource(station_ui::UiState::default())
            .add_plugins(AdaptiveFpsPlugin {
                capture_mode: false,
            });

        // First verify a walking NavWalker sets actors_walking=true -> 30 FPS.
        let mut walker =
            station_3d::NavWalker::idle_at(0.0, false, station_3d::chibi::WorkerAnim::Work);
        walker.set_path(
            vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)],
            0.0,
            false,
            station_3d::chibi::WorkerAnim::Work,
        );
        let walker_ent = app.world_mut().spawn(walker).id();
        app.update();
        assert!(app.world().resource::<AdaptiveFpsState>().actors_walking);
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 30);

        // Despawning the last walker must clear actors_walking=false -> 20 FPS idle.
        app.world_mut().despawn(walker_ent);
        app.update();
        assert!(
            !app.world().resource::<AdaptiveFpsState>().actors_walking,
            "actors_walking must reset to false when zero NavWalkers exist"
        );
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 20);

        // Timelapse recording boosts focused idle FPS from 20 to 30 via replay_or_clip.
        app.world_mut().resource_mut::<station_ui::UiState>().timelapse_recording = true;
        app.update();
        assert!(
            app.world().resource::<AdaptiveFpsState>().replay_or_clip,
            "timelapse_recording must set replay_or_clip=true"
        );
        assert_eq!(app.world().resource::<station_ui::UiState>().target_fps, 30);
    }
}
