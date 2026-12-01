pub mod drawers;
pub mod fonts;
pub mod i18n;
pub mod icons;
pub mod labels3d;
pub mod lite_view;
pub mod panel_view;
pub mod shell;
pub mod state;
pub mod theme;

use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy_egui::{EguiContext, EguiContextPass, EguiContexts, EguiRenderToImage, egui};
use std::path::PathBuf;
use std::sync::Arc;

pub use i18n::I18nStore;
pub use state::{ActiveDrawer, RewriteTarget, StageViewportRect, UiAction, UiPortraitCache, UiState, ViewMode};
use unicode_normalization::UnicodeNormalization;

/// Folds Vietnamese & Unicode text for accent-insensitive search (`đ/Đ -> d` + NFD strip + lowercase).
pub fn fold_search_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'đ' | 'Đ' => out.push('d'),
            other => {
                for decomp in other.nfd() {
                    if !unicode_normalization::char::is_combining_mark(decomp) {
                        for lc in decomp.to_lowercase() {
                            out.push(lc);
                        }
                    }
                }
            }
        }
    }
    out
}

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CaptureUiPass;

#[derive(Resource)]
struct HudAssetsDir(PathBuf);

#[derive(Resource, Default)]
struct CachedFontBundle(Option<fonts::FontBundle>);

#[derive(Component)]
struct FontsApplied;

/// Minimal P0 smoke HUD plugin (kept for `--capture-scene smoke` backward compatibility).
pub struct SmokeHudPlugin {
    pub assets_dir: PathBuf,
}

impl Plugin for SmokeHudPlugin {
    fn build(&self, app: &mut App) {
        let bundle = fonts::load_font_bundle(&self.assets_dir).ok();
        app.insert_resource(HudAssetsDir(self.assets_dir.clone()))
            .insert_resource(CachedFontBundle(bundle))
            .add_systems(EguiContextPass, render_primary_smoke_hud)
            .add_systems(CaptureUiPass, render_capture_smoke_hud);
    }
}

/// Full native Agents Station HUD, 2D Lite board, Drawers, and Harness Launcher Dock plugin.
pub struct StationUiPlugin {
    pub assets_dir: PathBuf,
    pub initial_state: UiState,
    pub initial_lang: String,
}

impl Plugin for StationUiPlugin {
    fn build(&self, app: &mut App) {
        let bundle = fonts::load_font_bundle(&self.assets_dir).ok();
        let i18n = I18nStore::load_from_assets(&self.assets_dir, &self.initial_lang);
        app.insert_resource(HudAssetsDir(self.assets_dir.clone()))
            .insert_resource(CachedFontBundle(bundle))
            .insert_resource(i18n)
            .insert_resource(self.initial_state.clone())
            .init_resource::<StageViewportRect>()
            .init_resource::<station_3d::UiInputCapture>()
            .configure_sets(
                PostUpdate,
                station_3d::CameraControlSet.after(bevy_egui::EguiPostUpdateSet::EndPass),
            )
            .add_systems(Update, tick_ui_timers)
            .add_systems(EguiContextPass, render_primary_station_ui)
            .add_systems(CaptureUiPass, render_capture_station_ui);
    }
}

fn tick_ui_timers(time: Res<Time>, mut state: ResMut<UiState>) {
    state.tick_toasts(time.delta_secs());
}

fn draw_server_banner(ctx: &egui::Context, state: &mut UiState, i18n: &I18nStore) {
    let Some(msg) = state.server_banner.clone() else {
        return;
    };
    egui::Area::new(egui::Id::new("station_server_banner"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 62.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgba_unmultiplied(64, 22, 22, 242))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 7))
                .stroke(egui::Stroke::new(1.4_f32, theme::STATUS_ERR))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            theme::heading_bold(i18n.tr("station.serverError"), 11.5)
                                .color(theme::STATUS_ERR),
                        );
                        ui.label(
                            egui::RichText::new(&msg)
                                .size(11.5)
                                .color(theme::TEXT_PRIMARY),
                        );
                        if ui.small_button("×").clicked() {
                            state.server_banner = None;
                        }
                    });
                });
        });
}

fn draw_full_station_ui(
    ctx: &egui::Context,
    state: &mut UiState,
    i18n: &I18nStore,
    stage_viewport: &mut StageViewportRect,
) {
    match state.view_mode {
        ViewMode::Mode3D => {
            stage_viewport.0 = Some(shell::draw_shell(ctx, state, i18n));
        }
        ViewMode::Lite2D => {
            let _ = shell::draw_shell(ctx, state, i18n);
            stage_viewport.0 = None;
        }
        ViewMode::PanelCompact => {
            stage_viewport.0 = None;
            panel_view::render_compact_panel_window(ctx, state, i18n);
        }
    }
    draw_server_banner(ctx, state, i18n);
    drawers::draw_active_drawer(ctx, state, i18n);
}

#[allow(clippy::too_many_arguments)]
fn render_primary_station_ui(
    mut contexts: EguiContexts,
    mut initialized: Local<bool>,
    mut cached: ResMut<CachedFontBundle>,
    assets_dir: Res<HudAssetsDir>,
    mut state: ResMut<UiState>,
    i18n: Res<I18nStore>,
    mut stage_viewport: ResMut<StageViewportRect>,
    mut ui_capture: ResMut<station_3d::UiInputCapture>,
    capture_q: Query<(), With<EguiRenderToImage>>,
) {
    let Some(ctx) = contexts.try_ctx_mut() else {
        return;
    };
    if !*initialized {
        if let Some(bundle) = cached.0.as_ref() {
            install_egui_fonts(ctx, bundle);
        } else if let Ok(bundle) = fonts::load_font_bundle(&assets_dir.0) {
            install_egui_fonts(ctx, &bundle);
        } else {
            install_fallback_bold_family(ctx);
        }
        if capture_q.is_empty() {
            cached.0 = None;
        }
        theme::apply_station_theme(ctx);
        *initialized = true;
    }
    if !is_bold_family_active(ctx) {
        ctx.request_repaint();
        return;
    }
    if capture_q.is_empty() {
        draw_full_station_ui(ctx, &mut state, &i18n, &mut stage_viewport);
    } else {
        let mut scratch = StageViewportRect::default();
        draw_full_station_ui(ctx, &mut state, &i18n, &mut scratch);
    }
    ui_capture.wants_keyboard = ctx.wants_keyboard_input();
    ui_capture.wants_pointer = ctx.wants_pointer_input();
}

fn render_capture_station_ui(
    mut commands: Commands,
    mut query: Query<(Entity, &mut EguiContext, Has<FontsApplied>), With<EguiRenderToImage>>,
    cached: Res<CachedFontBundle>,
    mut state: ResMut<UiState>,
    i18n: Res<I18nStore>,
    mut stage_viewport: ResMut<StageViewportRect>,
) {
    for (entity, mut ctx, applied) in &mut query {
        let egui_ctx = ctx.get_mut();
        if !applied {
            if let Some(bundle) = cached.0.as_ref() {
                install_egui_fonts(egui_ctx, bundle);
            } else {
                install_fallback_bold_family(egui_ctx);
            }
            theme::apply_station_theme(egui_ctx);
            commands.entity(entity).insert(FontsApplied);
        }
        if !is_bold_family_active(egui_ctx) {
            egui_ctx.request_repaint();
            continue;
        }
        draw_full_station_ui(egui_ctx, &mut state, &i18n, &mut stage_viewport);
    }
}

pub fn build_egui_font_definitions(bundle: &fonts::FontBundle) -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();

    let insert_chain = |defs: &mut egui::FontDefinitions, prefix: &str, chain: &[Vec<u8>]| -> Vec<String> {
        let mut names = Vec::with_capacity(chain.len() + 1);
        for (idx, bytes) in chain.iter().enumerate() {
            let name = format!("{prefix}_{idx}");
            defs.font_data
                .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes.clone())));
            names.push(name);
        }
        names
    };

    let mut prop_names = insert_chain(&mut defs, "be_vietnam_pro_400", &bundle.ui_regular);
    let mut med_names = insert_chain(&mut defs, "be_vietnam_pro_500", &bundle.ui_medium);
    let mut semi_names = insert_chain(&mut defs, "be_vietnam_pro_600", &bundle.ui_semibold);
    let mut bold_names = insert_chain(&mut defs, "be_vietnam_pro_700", &bundle.ui_bold);
    let mut xbold_names = insert_chain(&mut defs, "be_vietnam_pro_800", &bundle.ui_extrabold);
    let mut mono_names = insert_chain(&mut defs, "jetbrains_mono_400", &bundle.mono_regular);
    let mut mono_semi_names = insert_chain(&mut defs, "jetbrains_mono_600", &bundle.mono_semibold);

    let insert_single = |defs: &mut egui::FontDefinitions, name: &str, bytes: &[u8]| -> String {
        defs.font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes.to_vec())));
        name.to_owned()
    };

    let thai_400 = insert_single(&mut defs, "plex_thai_looped_400", &bundle.thai_regular);
    let thai_500 = insert_single(&mut defs, "plex_thai_looped_500", &bundle.thai_medium);
    let thai_600 = insert_single(&mut defs, "plex_thai_looped_600", &bundle.thai_semibold);
    let thai_700 = insert_single(&mut defs, "plex_thai_looped_700", &bundle.thai_bold);

    prop_names.push(thai_400.clone());
    mono_names.push(thai_400);
    med_names.push(thai_500);
    semi_names.push(thai_600.clone());
    mono_semi_names.push(thai_600);
    bold_names.push(thai_700.clone());
    xbold_names.push(thai_700);

    // Keep egui's built-in fallback fonts at the tail of each named family for symbols/emoji.
    let default_prop_tail = defs
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono_tail = defs
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    for (family_name, mut names, tail) in [
        (theme::FONT_MEDIUM, med_names, &default_prop_tail),
        (theme::FONT_SEMIBOLD, semi_names, &default_prop_tail),
        (theme::FONT_BOLD, bold_names, &default_prop_tail),
        (theme::FONT_EXTRABOLD, xbold_names, &default_prop_tail),
        (theme::FONT_MONO_SEMIBOLD, mono_semi_names, &default_mono_tail),
    ] {
        names.extend(tail.iter().cloned());
        defs.families
            .insert(egui::FontFamily::Name(family_name.into()), names);
    }

    let prop_family = defs.families.entry(egui::FontFamily::Proportional).or_default();
    for name in prop_names.into_iter().rev() {
        prop_family.insert(0, name);
    }

    let mono_family = defs.families.entry(egui::FontFamily::Monospace).or_default();
    for name in mono_names.into_iter().rev() {
        mono_family.insert(0, name);
    }

    defs
}

pub fn install_egui_fonts(ctx: &egui::Context, bundle: &fonts::FontBundle) {
    ctx.set_fonts(build_egui_font_definitions(bundle));
}

fn is_bold_family_active(ctx: &egui::Context) -> bool {
    let target = egui::FontFamily::Name(theme::FONT_BOLD.into());
    ctx.fonts(|f| f.families().contains(&target))
}

fn install_fallback_bold_family(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let fallback = defs
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallback = defs
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    for fam in [
        theme::FONT_MEDIUM,
        theme::FONT_SEMIBOLD,
        theme::FONT_BOLD,
        theme::FONT_EXTRABOLD,
    ] {
        defs.families
            .insert(egui::FontFamily::Name(fam.into()), fallback.clone());
    }
    defs.families.insert(
        egui::FontFamily::Name(theme::FONT_MONO_SEMIBOLD.into()),
        mono_fallback,
    );
    ctx.set_fonts(defs);
}

fn draw_smoke_badge(ctx: &egui::Context) {
    egui::Area::new(egui::Id::new("smoke_hud_badge"))
        .fixed_pos(egui::pos2(16.0, 16.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgba_unmultiplied(18, 20, 28, 235))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .stroke(egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(214, 100, 64)))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("agents-station · Tiếng Việt · ภาษาไทย")
                            .color(egui::Color32::from_rgb(245, 240, 232))
                            .size(16.0),
                    );
                });
        });
}

fn render_primary_smoke_hud(
    mut contexts: EguiContexts,
    mut font_installed: Local<bool>,
    cached: Res<CachedFontBundle>,
    assets_dir: Res<HudAssetsDir>,
) {
    let Some(ctx) = contexts.try_ctx_mut() else {
        return;
    };
    if !*font_installed {
        if let Some(bundle) = cached.0.as_ref() {
            install_egui_fonts(ctx, bundle);
        } else if let Ok(bundle) = fonts::load_font_bundle(&assets_dir.0) {
            install_egui_fonts(ctx, &bundle);
        } else {
            install_fallback_bold_family(ctx);
        }
        *font_installed = true;
    }
    draw_smoke_badge(ctx);
}

fn render_capture_smoke_hud(
    mut commands: Commands,
    mut query: Query<(Entity, &mut EguiContext, Has<FontsApplied>), With<EguiRenderToImage>>,
    cached: Res<CachedFontBundle>,
) {
    for (entity, mut ctx, applied) in &mut query {
        let egui_ctx = ctx.get_mut();
        if !applied {
            if let Some(bundle) = cached.0.as_ref() {
                install_egui_fonts(egui_ctx, bundle);
            }
            commands.entity(entity).insert(FontsApplied);
        }
        draw_smoke_badge(egui_ctx);
    }
}

pub fn ui_ready() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
    use bevy_egui::EguiPostUpdateSet;
    use std::time::Duration;

    #[test]
    fn same_frame_egui_input_capture_blocks_camera_control_without_one_frame_lag() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(ButtonInput::<KeyCode>::default())
            .insert_resource(ButtonInput::<MouseButton>::default())
            .add_event::<MouseMotion>()
            .add_event::<MouseWheel>()
            .add_plugins(station_3d::OfficeWorldRuntimePlugin {
                assets_dir: assets_dir.clone(),
            })
            .add_plugins(StationUiPlugin {
                assets_dir,
                initial_state: UiState::default(),
                initial_lang: "en".to_owned(),
            });

        // Simulate egui setting UiInputCapture during PostUpdate::EguiPostUpdateSet::EndPass
        // on the EXACT same frame that KeyF + MouseWheel arrive.
        app.add_systems(
            PostUpdate,
            (|mut cap: ResMut<station_3d::UiInputCapture>| {
                cap.wants_keyboard = true;
                cap.wants_pointer = true;
            })
            .in_set(EguiPostUpdateSet::EndPass),
        );

        let spec = station_3d::LayoutSpec::for_layout(station_3d::OfficeLayout::Pro);
        let mut cmds = app.world_mut().commands();
        station_3d::camera::spawn_office_camera(&mut cmds, &spec);
        app.world_mut().flush();

        let before = app.world().resource::<station_3d::camera::CameraRig>().clone();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyF);
        app.world_mut().send_event(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 5.0,
            window: Entity::PLACEHOLDER,
        });
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        app.update();

        let after = app.world().resource::<station_3d::camera::CameraRig>().clone();
        assert_eq!(
            after.first_person, before.first_person,
            "KeyF must be blocked on the exact same frame EguiPostUpdateSet::EndPass sets wants_keyboard"
        );
        assert_eq!(
            after.viewport_height, before.viewport_height,
            "MouseWheel must be blocked on the exact same frame EguiPostUpdateSet::EndPass sets wants_pointer"
        );
    }

    #[test]
    fn install_egui_fonts_registers_named_bold_family_with_vietnamese_and_thai_700() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = fonts::load_font_bundle(&assets_dir).expect("load_font_bundle");
        let defs = build_egui_font_definitions(&bundle);
        let bold_family = defs
            .families
            .get(&egui::FontFamily::Name(theme::FONT_BOLD.into()))
            .expect("named bold font family must be registered");
        assert!(
            bold_family.iter().any(|n| n.starts_with("be_vietnam_pro_700_")),
            "bold family must include BeVietnamPro-700 fonts"
        );
        assert!(
            bold_family.iter().any(|n| n == "plex_thai_looped_700"),
            "bold family must include PlexThaiLooped-700 Thai fallback"
        );

        let ctx = egui::Context::default();
        install_egui_fonts(&ctx, &bundle);
        let mut rendered = false;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label(theme::heading_bold(
                    "Agents Station · Tiếng Việt · ภาษาไทย",
                    15.0,
                ));
                rendered = true;
            });
        });
        assert!(rendered);
    }

    #[test]
    fn bold_family_guard_prevents_frame_zero_panic_when_fonts_installed_inside_pass() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let bundle = fonts::load_font_bundle(&assets_dir).expect("load_font_bundle");
        let ctx = egui::Context::default();

        let mut frame0_ready = true;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            install_egui_fonts(ctx, &bundle);
            frame0_ready = is_bold_family_active(ctx);
        });
        assert!(
            !frame0_ready,
            "egui defers set_fonts until the next frame, so frame 0 must detect bold as not yet active"
        );

        let mut frame1_ready = false;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            frame1_ready = is_bold_family_active(ctx);
            if frame1_ready {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.label(theme::heading_bold("Phiên làm việc", 16.0));
                });
            }
        });
        assert!(frame1_ready, "frame 1 must have bold font family active");
    }
}
