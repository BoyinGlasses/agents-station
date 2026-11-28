//! Detailed leisure props matching Golden Oracle `src/office/world/props/`:
//! - `tv.js` (`WallTv`)
//! - `game-tv.js` + `tv-games.js` (`GameTv`, 256×144 live pixel games + dynamic ambilight `PointLight`)
//! - `arcade.js` (`ArcadeCabinet`, 128×96 live in-place Space Invaders + coin insert)
//! - `billiards.js` (`BilliardsTable`, 16 numbered balls, 6 pockets, cue stand + chalk + break physics)
//! - `karaoke.js` (`KaraokeBooth`, hinged glass door, bench, dual speakers, 2 mics, headphones, scrolling lyric bar)

use crate::cast::{CastClock, KARAOKE_SONGS, KaraokeStage, OfficeGamesState};
use crate::furniture::{ClockTimeOverride, ServerRackTelemetry};
use crate::interact::{InteractiveProp, PropActivated};
use crate::layout::LayoutSpec;
use crate::lights::LightingState;
use crate::palette::{WorldEntity, WorldPalette};
use crate::people::LiveSessionWorker;
use crate::props_detail::PropsLiveTelemetry;
use crate::SharedFontEngine;
use bevy::ecs::event::EventCursor;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use station_canvas2d::boards_and_social::{
    KaraokeScreenStage, draw_karaoke_screen_live, draw_wall_tv_live,
};
use station_canvas2d::office_surfaces::{
    TvStatsInput, draw_arcade_marquee, draw_billiards_ball, draw_billiards_felt, draw_karaoke_band,
    draw_karaoke_qr_badge, draw_radial_glow, draw_stats_tv,
};
use station_canvas2d::{
    ARCADE_H, ARCADE_W, ArcadeScreenSim, Canvas2d, FontEngine, RgbaSurface, TV_H, TV_W,
    TextAlign, TvGameKind, TvGamesSim, hex,
};
use std::collections::hash_map::DefaultHasher;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use std::hash::{Hash, Hasher};

/// Returns `true` only for the lounge console `GameTv` prop ids — never `"tv"` (`WallTv`).
pub fn is_game_tv_prop_id(id: &str) -> bool {
    matches!(id, "game-tv" | "game_tv" | "gametv")
}

/* ---------- Components ---------- */

#[derive(Component)]
pub struct WallTv {
    pub screen_mat: Handle<StandardMaterial>,
    pub timer: f32,
    pub last_hash: u64,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct GameTvGamepad;

#[derive(Component)]
pub struct GameTv {
    pub sim: TvGamesSim,
    pub screen_image: Handle<Image>,
    pub ambilight: Entity,
    pub glow_mat: Handle<StandardMaterial>,
    pub router_led_mat: Handle<StandardMaterial>,
    pub power_led_mat: Handle<StandardMaterial>,
    pub gamepad_ents: [Entity; 2],
    pub preview_active: bool,
    pub was_active: bool,
    pub accum: f32,
    pub smooth_rgb: Vec3,
}

#[derive(Component)]
pub struct GameTvAmbilight;

#[derive(Component)]
pub struct ArcadeCabinet {
    pub sim: ArcadeScreenSim,
    pub screen_image: Handle<Image>,
    pub screen_mat: Handle<StandardMaterial>,
    pub marquee_mat: Handle<StandardMaterial>,
    pub accum: f32,
}

#[derive(Component)]
pub struct BilliardsTable {
    pub active: bool,
    pub rack_cooldown: f32,
    pub player_turn: bool,
    pub npc_waiting: bool,
    pub npc_delay: f32,
    pub prev_potted: u32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct BilliardsAimGuide;

#[derive(Component, Debug, Clone, Copy)]
pub struct BilliardsAimGhost;

#[derive(Component, Debug, Clone, Copy)]
pub struct BilliardsBall {
    pub number: u8,
    pub pos: Vec2,
    pub vel: Vec2,
    pub pocketed: bool,
    pub drop_t: f32,
}

/// Integrates a spherical billiard ball's rolling quaternion over `dt` for horizontal velocity
/// `vel_xz` (`rad = v * dt / r`), returning `rot` unchanged (no NaN) when nearly stationary.
pub fn integrate_ball_roll(rot: Quat, vel_xz: Vec2, dt: f32, radius: f32) -> Quat {
    let spd2 = vel_xz.length_squared();
    if spd2 < 1e-10 || dt <= 0.0 || radius <= 1e-6 {
        return rot;
    }
    let speed = spd2.sqrt();
    let axis = Vec3::new(vel_xz.y / speed, 0.0, -vel_xz.x / speed);
    let angle = (speed * dt) / radius;
    (Quat::from_axis_angle(axis, angle) * rot).normalize()
}

#[derive(Component, Debug, Clone, Copy)]
pub struct BilliardsPocket;

#[derive(Component, Debug, Clone, Copy)]
pub struct KaraokeNoteSprite {
    pub slot: usize,
}

#[derive(Component)]
pub struct KaraokeBooth {
    pub door_pivot: Entity,
    pub door_open: f32,
    pub target_open: f32,
    pub led_mat: Handle<StandardMaterial>,
    pub ceil_mat: Handle<StandardMaterial>,
    pub screen_mat: Handle<StandardMaterial>,
    pub mic_ents: [Entity; 2],
    pub note_ents: [Entity; 4],
    pub note_mats: [Handle<StandardMaterial>; 4],
    pub last_draw_t: f32,
}

#[derive(Component)]
pub struct KaraokeDoorPivot;

#[derive(Component)]
pub struct KaraokeMic;

#[derive(Component)]
pub struct KaraokeSpeaker;

#[derive(Component)]
pub struct KaraokeBench;

#[derive(Component)]
pub struct KaraokeLyricBar {
    pub phase: f32,
}

/* ---------- Billiards constants (exact Oracle billiards.js) ---------- */

const BIL_PX: f32 = 0.47;
const BIL_PZ: f32 = 0.93;
const BIL_CLOTH_Y: f32 = 0.79;
const BIL_BALL_R: f32 = 0.025;
const BIL_CUSH: f32 = 0.04;
const BIL_RAIL: f32 = 0.085;
const BIL_OX: f32 = BIL_PX + BIL_CUSH + BIL_RAIL;
const BIL_OZ: f32 = BIL_PZ + BIL_CUSH + BIL_RAIL;
const BIL_RAIL_Y: f32 = BIL_CLOTH_Y + 0.045;

const POCKET_SPECS: [(f32, f32, f32); 6] = [
    (-(BIL_PX + 0.012), -(BIL_PZ + 0.012), 0.056),
    (BIL_PX + 0.012, -(BIL_PZ + 0.012), 0.056),
    (-(BIL_PX + 0.03), 0.0, 0.050),
    (BIL_PX + 0.03, 0.0, 0.050),
    (-(BIL_PX + 0.012), BIL_PZ + 0.012, 0.056),
    (BIL_PX + 0.012, BIL_PZ + 0.012, 0.056),
];

fn racked_ball_pos(number: u8) -> Vec2 {
    if number == 0 {
        return Vec2::new(0.0, 0.50);
    }
    // Classic 5-row triangle rack at foot spot (z = -0.44), 8-ball centered in row 3
    let order: [u8; 15] = [1, 9, 2, 10, 8, 3, 11, 4, 12, 5, 13, 6, 14, 7, 15];
    let slot = order.iter().position(|&n| n == number).unwrap_or(0);
    let mut rem = slot;
    let mut row = 0usize;
    while rem > row {
        rem -= row + 1;
        row += 1;
    }
    let gap = BIL_BALL_R * 2.04;
    let x = (rem as f32 - (row as f32) * 0.5) * gap;
    let z = -0.44 - (row as f32) * gap * 0.866;
    Vec2::new(x, z)
}

/* ---------- Spawning ---------- */

pub fn spawn_leisure_props(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
) {
    spawn_wall_tv(commands, palette, materials, images, fonts, spec);
    spawn_arcade(commands, palette, materials, images, fonts, spec);
    if let Some([gx, gz]) = spec.game_tv {
        spawn_game_tv(commands, palette, materials, images, gx, gz);
    }
    if let Some([bx, bz]) = spec.bil {
        spawn_billiards(commands, palette, materials, images, fonts, bx, bz);
    }
    if let Some([kx, kz, kry]) = spec.ktv {
        spawn_karaoke_booth(commands, palette, materials, images, fonts, kx, kz, kry);
    }
}

fn spawn_wall_tv(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
) {
    let [tx, ty, tz, try_] = spec.tv;
    let rot = Quat::from_rotation_y(try_);
    let bezel = palette.mat(materials, "#15181E", 0.4, 0.15);
    let tv_surf = draw_stats_tv(
        &TvStatsInput {
            title: "AGENTS STATION · LIVE".into(),
            clock_hhmm: "16:20".into(),
            ram_pct: Some(38),
            ram_critical: false,
            cpu_pct: 14,
            working: 4,
            waiting: 1,
            resting: 2,
            today_summary: "72 prompts · 34 cmds".into(),
            plan_pct: Some(52),
            pulse_30m: [
                2, 3, 1, 4, 6, 5, 3, 2, 7, 8, 4, 3, 5, 6, 8, 9, 7, 5, 3, 4, 6, 7, 8, 5, 4, 3, 6, 8,
                7, 5,
            ],
        },
        fonts,
    );
    let screen_mat = palette.textured_unlit_screen(images, materials, tv_surf);

    commands
        .spawn((
            WorldEntity,
            WallTv {
                screen_mat: screen_mat.clone(),
                timer: 0.0,
                last_hash: 0,
            },
            InteractiveProp::new("tv", "server", "Live Machine Stats TV"),
            Transform::from_xyz(tx, ty, tz).with_rotation(rot),
            Visibility::default(),
        ))
        .with_children(|g| {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_rbox.clone()),
                MeshMaterial3d(bezel),
                Transform::from_scale(Vec3::new(2.32, 1.34, 0.08)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(screen_mat),
                Transform::from_xyz(0.0, 0.0, 0.046).with_scale(Vec3::new(2.18, 1.2, 1.0)),
            ));
        });
}

fn spawn_arcade(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
) {
    let [ax, az] = spec.arc;
    let cab_m = palette.mat(materials, "#4B2E83", 0.55, 0.05);
    let trim_m = palette.emissive(materials, "#F72585", 1.25);
    let deck_m = palette.mat(materials, "#2A1B4F", 0.5, 0.05);
    let shaft_m = palette.mat(materials, "#222222", 0.4, 0.4);
    let knob_m = palette.mat(materials, "#E63946", 0.3, 0.0);

    let mut sim = ArcadeScreenSim::new();
    sim.draw_arcade_frame(1.8, false);
    let (screen_image, screen_mat) = palette.dynamic_pixel_screen(
        images,
        materials,
        ARCADE_W as u32,
        ARCADE_H as u32,
        sim.rgba(),
    );
    let marquee_mat = palette.textured_unlit(images, materials, draw_arcade_marquee(fonts));

    commands
        .spawn((
            WorldEntity,
            ArcadeCabinet {
                sim,
                screen_image,
                screen_mat: screen_mat.clone(),
                marquee_mat: marquee_mat.clone(),
                accum: 0.0,
            },
            InteractiveProp::new("arcade", "lounge", "Arcade Cabinet"),
            Transform::from_xyz(ax, 0.0, az),
            Visibility::default(),
        ))
        .with_children(|g| {
            // Main rounded cabinet + neon side strips
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_rbox.clone()),
                MeshMaterial3d(cab_m),
                Transform::from_xyz(0.0, 0.875, 0.0).with_scale(Vec3::new(0.8, 1.75, 0.7)),
            ));
            for sx in [-0.405_f32, 0.405] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(trim_m.clone()),
                    Transform::from_xyz(sx, 0.95, 0.0).with_scale(Vec3::new(0.02, 1.5, 0.5)),
                ));
            }
            // Angled control deck + joystick + 3 buttons (`arcade.js:44-47`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_rbox.clone()),
                MeshMaterial3d(deck_m),
                Transform::from_xyz(0.0, 0.98, 0.42)
                    .with_rotation(Quat::from_rotation_x(0.25))
                    .with_scale(Vec3::new(0.76, 0.1, 0.32)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(shaft_m),
                Transform::from_xyz(-0.18, 1.06, 0.44).with_scale(Vec3::new(0.024, 0.10, 0.024)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_sphere.clone()),
                MeshMaterial3d(knob_m),
                Transform::from_xyz(-0.18, 1.12, 0.44).with_scale(Vec3::splat(0.07)),
            ));
            for (k, hex) in [(0, "#FFD166"), (1, "#4CC9F0"), (2, "#7CFC9A")] {
                let bm = palette.mat(materials, hex, 0.35, 0.0);
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(bm),
                    Transform::from_xyz(0.04 + (k as f32) * 0.08, 1.05, 0.46)
                        .with_scale(Vec3::new(0.05, 0.02, 0.05)),
                ));
            }
            // Live nearest-neighbor invaders screen + glowing marquee (`arcade.js:56-60`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(screen_mat),
                Transform::from_xyz(0.0, 1.38, 0.356)
                    .with_rotation(Quat::from_rotation_x(-0.18))
                    .with_scale(Vec3::new(0.58, 0.44, 1.0)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(marquee_mat),
                Transform::from_xyz(0.0, 1.66, 0.358).with_scale(Vec3::new(0.74, 0.19, 1.0)),
            ));
        });
}

fn spawn_game_tv(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    gx: f32,
    gz: f32,
) {
    let walnut = palette.mat(materials, "#6B4A33", 0.6, 0.0);
    let dark = palette.mat(materials, "#2A2420", 0.7, 0.0);
    let oak = palette.mat(materials, "#B58A60", 0.55, 0.0);
    let black = palette.mat(materials, "#16181C", 0.35, 0.2);
    let steel = palette.mat(materials, "#2C3036", 0.4, 0.5);
    let white = palette.mat(materials, "#F4F5F7", 0.35, 0.0);
    let router_m = palette.mat(materials, "#F4F4F2", 0.5, 0.0);
    let router_led_mat = palette.owned_emissive(materials, "#3BD15A", 1.3);
    let con_led = palette.emissive(materials, "#8EC5FF", 1.8);
    let bar_m = palette.mat(materials, "#22252B", 0.5, 0.0);
    let grille_m = palette.mat(materials, "#3A3E46", 0.9, 0.0);
    let pot_m = palette.mat(materials, "#E8E2D6", 0.6, 0.0);
    let leaf_m = palette.mat(materials, "#4E8B4A", 0.8, 0.0);
    let pad_light = palette.mat(materials, "#F2F3F5", 0.45, 0.0);
    let pad_dark = palette.mat(materials, "#1F2329", 0.45, 0.0);
    let pad_trim = palette.mat(materials, "#1C1F25", 0.5, 0.0);
    let pad_bar = palette.emissive(materials, "#5FA8FF", 1.1);
    let power_led = palette.owned_emissive(materials, "#D63A3A", 1.1);

    let mut sim = TvGamesSim::new(TvGameKind::Football, 2026);
    sim.fill_standby();
    let (screen_image, screen_mat) = palette.dynamic_pixel_screen(
        images,
        materials,
        TV_W as u32,
        TV_H as u32,
        sim.rgba(),
    );

    // Soft additive wall glow behind TV (`game-tv.js:69-74`: hidden while TV is in standby)
    let glow_tex = palette.upload_surface(images, draw_radial_glow());
    let glow_mat = palette.textured_additive_unlit(
        materials,
        glow_tex,
        Color::srgba(0.37, 0.66, 1.0, 0.0),
    );

    let tv_y0 = 0.995_f32;
    let ambilight_ent = commands
        .spawn((
            WorldEntity,
            GameTvAmbilight,
            PointLight {
                color: Color::srgb(0.05, 0.05, 0.05),
                intensity: 0.0,
                range: 5.5,
                shadows_enabled: false,
                ..default()
            },
            Transform::from_xyz(gx, tv_y0 + 0.08, gz - 0.14),
        ))
        .id();

    let mut pad_ids = [Entity::PLACEHOLDER; 2];
    let root = commands
        .spawn((
            WorldEntity,
            InteractiveProp::new("game-tv", "lounge", "Lounge Console TV"),
            Transform::from_xyz(gx, 0.0, gz),
            Visibility::default(),
        ))
        .id();

    commands.entity(root).with_children(|g| {
        // 4 steel legs + walnut media unit boards + open cubbies + oak top (`game-tv.js:33-45`)
        for sx in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(steel.clone()),
                    Transform::from_xyz(sx * 0.82, 0.04, sz * 0.16)
                        .with_scale(Vec3::new(0.032, 0.08, 0.032)),
                ));
            }
        }
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(walnut.clone()),
            Transform::from_xyz(0.0, 0.095, 0.0).with_scale(Vec3::new(1.8, 0.03, 0.42)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(walnut.clone()),
            Transform::from_xyz(0.0, 0.29, -0.20).with_scale(Vec3::new(1.8, 0.42, 0.02)),
        ));
        for sx in [-1.0_f32, 1.0] {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(walnut.clone()),
                Transform::from_xyz(sx * 0.885, 0.29, 0.0).with_scale(Vec3::new(0.03, 0.42, 0.42)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(walnut.clone()),
                Transform::from_xyz(sx * 0.30, 0.30, 0.0).with_scale(Vec3::new(0.03, 0.39, 0.40)),
            ));
            // Slatted side doors + steel handles
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(walnut.clone()),
                Transform::from_xyz(sx * 0.5925, 0.30, 0.20)
                    .with_scale(Vec3::new(0.555, 0.38, 0.02)),
            ));
            for i in 0..9 {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(oak.clone()),
                    Transform::from_xyz(sx * (0.36 + (i as f32) * 0.058), 0.30, 0.215)
                        .with_scale(Vec3::new(0.035, 0.36, 0.012)),
                ));
            }
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(steel.clone()),
                Transform::from_xyz(sx * 0.335, 0.30, 0.228)
                    .with_scale(Vec3::new(0.012, 0.09, 0.012)),
            ));
        }
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(oak),
            Transform::from_xyz(0.0, 0.515, 0.0).with_scale(Vec3::new(1.82, 0.03, 0.44)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(dark),
            Transform::from_xyz(0.0, 0.30, -0.183).with_scale(Vec3::new(0.57, 0.39, 0.01)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(walnut),
            Transform::from_xyz(0.0, 0.30, 0.0).with_scale(Vec3::new(0.57, 0.02, 0.38)),
        ));

        // Router + blinking LED + 4 standing game boxes (`game-tv.js:46-49`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(router_m),
            Transform::from_xyz(-0.06, 0.13, 0.0).with_scale(Vec3::new(0.22, 0.04, 0.15)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(router_led_mat.clone()),
            Transform::from_xyz(-0.06, 0.135, 0.077).with_scale(Vec3::new(0.06, 0.008, 0.004)),
        ));
        for (i, hex) in ["#2B6CB0", "#C53030", "#2F855A", "#E0A526"]
            .into_iter()
            .enumerate()
        {
            let bm = palette.mat(materials, hex, 0.6, 0.0);
            let rot = if i == 3 {
                Quat::from_rotation_z(0.18)
            } else {
                Quat::IDENTITY
            };
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(bm),
                Transform::from_xyz(-0.20 + (i as f32) * 0.026, 0.396, 0.02)
                    .with_rotation(rot)
                    .with_scale(Vec3::new(0.022, 0.17, 0.13)),
            ));
        }

        // TV pedestal, bezel, back, power LED, live 256×144 screen, wall glow (`game-tv.js:52-74`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(steel.clone()),
            Transform::from_xyz(0.0, 0.536, -0.02).with_scale(Vec3::new(0.34, 0.012, 0.20)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(steel),
            Transform::from_xyz(0.0, 0.60, -0.07).with_scale(Vec3::new(0.07, 0.11, 0.03)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(black.clone()),
            Transform::from_xyz(0.0, tv_y0, -0.06).with_scale(Vec3::new(1.25, 0.72, 0.03)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(black.clone()),
            Transform::from_xyz(0.0, tv_y0, -0.095).with_scale(Vec3::new(1.12, 0.59, 0.04)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_plane.clone()),
            MeshMaterial3d(screen_mat),
            Transform::from_xyz(0.0, tv_y0, -0.043).with_scale(Vec3::new(1.22, 0.69, 1.0)),
        ));
        // Subtle 0.05-alpha glass sheen plane across TV screen (`game-tv.js:64-65`)
        let sheen_m = palette.add_owned_material(
            materials,
            StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, 0.05),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
        );
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_plane.clone()),
            MeshMaterial3d(sheen_m),
            Transform::from_xyz(0.0, tv_y0, -0.0422).with_scale(Vec3::new(1.22, 0.69, 1.0)),
            bevy::pbr::NotShadowCaster,
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(power_led.clone()),
            Transform::from_xyz(0.50, tv_y0 - 0.354, -0.043)
                .with_scale(Vec3::new(0.014, 0.006, 0.004)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_plane.clone()),
            MeshMaterial3d(glow_mat.clone()),
            Transform::from_xyz(0.0, tv_y0 + 0.05, -0.195).with_scale(Vec3::new(2.3, 1.45, 1.0)),
        ));

        // Standing console (black core, 2 white wings, blue LED, base, `game-tv.js:77-82`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(black.clone()),
            Transform::from_xyz(0.74, 0.73, -0.04).with_scale(Vec3::new(0.10, 0.38, 0.25)),
        ));
        for sx in [-1.0_f32, 1.0] {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(white.clone()),
                Transform::from_xyz(0.74 + sx * 0.055, 0.74, -0.04)
                    .with_scale(Vec3::new(0.02, 0.40, 0.27)),
            ));
        }
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(con_led),
            Transform::from_xyz(0.808, 0.75, 0.08).with_scale(Vec3::new(0.006, 0.30, 0.006)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(black),
            Transform::from_xyz(0.74, 0.54, -0.04).with_scale(Vec3::new(0.16, 0.02, 0.14)),
        ));

        // Soundbar + grille + ceramic pot plant (`game-tv.js:83-86`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(bar_m),
            Transform::from_xyz(0.0, 0.56, 0.13).with_scale(Vec3::new(0.86, 0.06, 0.09)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(grille_m),
            Transform::from_xyz(0.0, 0.56, 0.176).with_scale(Vec3::new(0.80, 0.045, 0.004)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_cyl.clone()),
            MeshMaterial3d(pot_m),
            Transform::from_xyz(-0.78, 0.60, 0.02).with_scale(Vec3::new(0.15, 0.15, 0.15)),
        ));
        for i in 0..7 {
            let a = (i as f32) * 0.9;
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_sphere.clone()),
                MeshMaterial3d(leaf_m.clone()),
                Transform::from_xyz(
                    -0.78 + a.cos() * 0.05,
                    0.72 + ((i % 3) as f32) * 0.04,
                    0.02 + a.sin() * 0.05,
                )
                .with_rotation(Quat::from_rotation_y(a))
                .with_scale(Vec3::new(0.09, 0.05, 0.15)),
            ));
        }

        // Two detailed gamepads resting on unit when idle (`game-tv.js:88-90`)
        for (idx, (px, pz, ry, body_m)) in [
            (-0.57_f32, 0.11_f32, 0.30_f32, pad_light),
            (0.55, 0.15, -0.22, pad_dark),
        ]
        .into_iter()
        .enumerate()
        {
            pad_ids[idx] = g
                .spawn((
                    WorldEntity,
                    GameTvGamepad,
                    Transform::from_xyz(px, 0.53, pz).with_rotation(Quat::from_rotation_y(ry)),
                    Visibility::Inherited,
                ))
                .with_children(|p| {
                p.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(body_m.clone()),
                    Transform::from_xyz(0.0, 0.016, 0.0).with_scale(Vec3::new(0.15, 0.03, 0.068)),
                ));
                for sx in [-1.0_f32, 1.0] {
                    p.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_sphere.clone()),
                        MeshMaterial3d(body_m.clone()),
                        Transform::from_xyz(sx * 0.058, 0.016, 0.03)
                            .with_scale(Vec3::new(0.05, 0.03, 0.075)),
                    ));
                    p.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(pad_trim.clone()),
                        Transform::from_xyz(sx * 0.032, 0.034, 0.012)
                            .with_scale(Vec3::new(0.022, 0.008, 0.022)),
                    ));
                }
                p.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(pad_trim.clone()),
                    Transform::from_xyz(0.0, 0.032, -0.01)
                        .with_scale(Vec3::new(0.05, 0.004, 0.026)),
                ));
                p.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(pad_bar.clone()),
                    Transform::from_xyz(0.0, 0.026, -0.034)
                        .with_scale(Vec3::new(0.044, 0.004, 0.005)),
                ));
                })
                .id();
        }
    });

    commands.entity(root).insert(GameTv {
        sim,
        screen_image,
        ambilight: ambilight_ent,
        glow_mat,
        router_led_mat,
        power_led_mat: power_led,
        gamepad_ents: pad_ids,
        preview_active: false,
        was_active: false,
        accum: 0.0,
        smooth_rgb: Vec3::ZERO,
    });
}

fn spawn_billiards(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    bx: f32,
    bz: f32,
) {
    let walnut = palette.mat(materials, "#5A3A26", 0.45, 0.0);
    let body_m = palette.mat(materials, "#3E281B", 0.55, 0.0);
    let cush_m = palette.mat(materials, "#256B43", 0.85, 0.0);
    let black = palette.mat(materials, "#060607", 0.9, 0.0);
    let pearl = palette.mat(materials, "#F3EBDD", 0.3, 0.2);
    let brass = palette.mat(materials, "#B8923E", 0.35, 0.7);
    let chalk_m = palette.mat(materials, "#3B6FB6", 0.8, 0.0);
    let rug_m = palette.mat(materials, "#7A2E2A", 0.92, 0.0);
    let felt_m = palette.textured_lit(images, materials, draw_billiards_felt(), 0.95);
    let guide_m = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.78),
            emissive: LinearRgba::new(0.85, 0.85, 0.85, 1.0),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        },
    );
    let ghost_m = palette.add_owned_material(
        materials,
        StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.85),
            emissive: LinearRgba::new(0.95, 0.95, 0.95, 1.0),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        },
    );

    let tbl = commands
        .spawn((
            WorldEntity,
            BilliardsTable {
                active: false,
                rack_cooldown: 0.0,
                player_turn: true,
                npc_waiting: false,
                npc_delay: 0.0,
                prev_potted: 0,
            },
            InteractiveProp::new("billiards", "lounge", "Pool Table"),
            Transform::from_xyz(bx, 0.0, bz),
            Visibility::default(),
        ))
        .id();

    commands.entity(tbl).with_children(|g| {
        // White 3D cue aim ray & ghost contact ring (toggled during FP Billiards aiming)
        g.spawn((
            WorldEntity,
            BilliardsAimGuide,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(guide_m),
            Transform::from_xyz(0.0, BIL_CLOTH_Y + 0.005, 0.0).with_scale(Vec3::new(0.006, 0.003, 0.5)),
            Visibility::Hidden,
        ));
        g.spawn((
            WorldEntity,
            BilliardsAimGhost,
            Mesh3d(palette.thin_ring.clone()),
            MeshMaterial3d(ghost_m),
            Transform::from_xyz(0.0, BIL_CLOTH_Y + 0.006, 0.0)
                .with_scale(Vec3::new(BIL_BALL_R * 2.0, 0.01, BIL_BALL_R * 2.0)),
            Visibility::Hidden,
        ));
        // Rounded burgundy rug under pool table (`billiards.js:47`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_rug_rounded.clone()),
            MeshMaterial3d(rug_m),
            Transform::from_xyz(0.0, 0.008, 0.0).with_scale(Vec3::new(2.4, 0.014, 3.2)),
        ));
        // Apron, lip, 6 turned walnut legs + collars/feet, stretcher (`billiards.js:50-58`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(body_m),
            Transform::from_xyz(0.0, BIL_CLOTH_Y - 0.10, 0.0)
                .with_scale(Vec3::new(BIL_OX * 2.0, 0.16, BIL_OZ * 2.0)),
        ));
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(walnut.clone()),
            Transform::from_xyz(0.0, BIL_CLOTH_Y - 0.18, 0.0)
                .with_scale(Vec3::new(BIL_OX * 2.0 + 0.02, 0.025, BIL_OZ * 2.0 + 0.02)),
        ));
        for sx in [-1.0_f32, 1.0] {
            for z in [-1.0_f32, 0.0, 1.0] {
                let lx = sx * (BIL_OX - 0.10);
                let lz = z * (BIL_OZ - 0.12);
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(walnut.clone()),
                    Transform::from_xyz(lx, 0.33, lz).with_scale(Vec3::new(0.10, 0.50, 0.10)),
                ));
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(walnut.clone()),
                    Transform::from_xyz(lx, 0.56, lz).with_scale(Vec3::new(0.14, 0.06, 0.14)),
                ));
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(walnut.clone()),
                    Transform::from_xyz(lx, 0.035, lz).with_scale(Vec3::new(0.13, 0.07, 0.13)),
                ));
            }
        }
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_box.clone()),
            MeshMaterial3d(walnut.clone()),
            Transform::from_xyz(0.0, 0.20, 0.0)
                .with_scale(Vec3::new(0.07, 0.07, BIL_OZ * 2.0 - 0.30)),
        ));

        // Green felt playing surface (`billiards.js:61-62`)
        g.spawn((
            WorldEntity,
            Mesh3d(palette.unit_plane.clone()),
            MeshMaterial3d(felt_m),
            Transform::from_xyz(0.0, BIL_CLOTH_Y, 0.0)
                .with_rotation(Quat::from_rotation_x(-FRAC_PI_2))
                .with_scale(Vec3::new(
                    BIL_PX * 2.0 + BIL_CUSH * 2.0,
                    BIL_PZ * 2.0 + BIL_CUSH * 2.0,
                    1.0,
                )),
        ));

        // Cushions & walnut rails broken at the 6 pockets (`billiards.js:63-73`)
        let gap_c = 0.07_f32;
        let gap_m = 0.055_f32;
        for sx in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let len = (BIL_PZ - gap_c) - gap_m;
                let zc = sz * (gap_m + len * 0.5);
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(cush_m.clone()),
                    Transform::from_xyz(sx * (BIL_PX + BIL_CUSH * 0.5), BIL_CLOTH_Y + 0.018, zc)
                        .with_scale(Vec3::new(BIL_CUSH, 0.035, len)),
                ));
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(walnut.clone()),
                    Transform::from_xyz(
                        sx * (BIL_PX + BIL_CUSH + BIL_RAIL * 0.5),
                        BIL_RAIL_Y - 0.02,
                        zc,
                    )
                    .with_scale(Vec3::new(BIL_RAIL, 0.05, len + 0.05)),
                ));
            }
        }
        for sz in [-1.0_f32, 1.0] {
            let len = (BIL_PX - gap_c) * 2.0;
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(cush_m.clone()),
                Transform::from_xyz(0.0, BIL_CLOTH_Y + 0.018, sz * (BIL_PZ + BIL_CUSH * 0.5))
                    .with_scale(Vec3::new(len, 0.035, BIL_CUSH)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(walnut.clone()),
                Transform::from_xyz(
                    0.0,
                    BIL_RAIL_Y - 0.02,
                    sz * (BIL_PZ + BIL_CUSH + BIL_RAIL * 0.5),
                )
                .with_scale(Vec3::new(len + 0.05, 0.05, BIL_RAIL)),
            ));
        }

        // 6 dark pockets + open 1.15π leather hoods + brass lip facing rails (`billiards.js:77-83`)
        let leather_hood_m = palette.add_owned_material(
            materials,
            StandardMaterial {
                base_color: crate::palette::srgb_hex("#1F1612"),
                perceptual_roughness: 0.6,
                cull_mode: None,
                double_sided: true,
                ..default()
            },
        );
        for (px, pz, pr) in POCKET_SPECS {
            let sx = px.signum();
            let sz = if pz.abs() < 0.05 { 0.0 } else { pz.signum() };
            let hood_yaw = 0.575 * PI - sz.atan2(sx);
            let hood_rot = Quat::from_rotation_y(hood_yaw) * Quat::from_rotation_x(FRAC_PI_2);
            let sc = (pr + 0.008) / 0.060;
            g.spawn((
                WorldEntity,
                BilliardsPocket,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(black.clone()),
                Transform::from_xyz(px, BIL_CLOTH_Y - 0.042, pz)
                    .with_scale(Vec3::new(pr * 2.0, 0.09, pr * 2.0)),
            ));
            // 3-part pocket jaw: leather ring cap, vertical leather skirt, brass rim (`billiards.js:80-82`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.bil_pocket_arc_mesh.clone()),
                MeshMaterial3d(leather_hood_m.clone()),
                Transform::from_xyz(px, BIL_RAIL_Y + 0.006, pz)
                    .with_rotation(hood_rot)
                    .with_scale(Vec3::new(sc * 1.24, sc * 1.24, 0.45)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.bil_pocket_arc_mesh.clone()),
                MeshMaterial3d(leather_hood_m.clone()),
                Transform::from_xyz(px, BIL_RAIL_Y - 0.022, pz)
                    .with_rotation(hood_rot)
                    .with_scale(Vec3::new(sc * 1.18, sc * 1.18, 2.2)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.bil_pocket_arc_mesh.clone()),
                MeshMaterial3d(brass.clone()),
                Transform::from_xyz(px, BIL_RAIL_Y + 0.008, pz)
                    .with_rotation(hood_rot)
                    .with_scale(Vec3::new(sc, sc, 0.6)),
            ));
        }

        // Pearl diamonds on rails + 2 blue chalk cubes (`billiards.js:85-91`)
        for sx in [-1.0_f32, 1.0] {
            for k in [-3, -2, -1, 1, 2, 3] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(pearl.clone()),
                    Transform::from_xyz(
                        sx * (BIL_PX + BIL_CUSH + BIL_RAIL * 0.5),
                        BIL_RAIL_Y + 0.006,
                        (k as f32) * BIL_PZ * 0.25,
                    )
                    .with_rotation(Quat::from_rotation_y(FRAC_PI_4))
                    .with_scale(Vec3::new(0.016, 0.004, 0.016)),
                ));
            }
        }
        for sz in [-1.0_f32, 1.0] {
            for k in [-1, 0, 1] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(pearl.clone()),
                    Transform::from_xyz(
                        (k as f32) * BIL_PX * 0.5,
                        BIL_RAIL_Y + 0.006,
                        sz * (BIL_PZ + BIL_CUSH + BIL_RAIL * 0.5),
                    )
                    .with_rotation(Quat::from_rotation_y(FRAC_PI_4))
                    .with_scale(Vec3::new(0.016, 0.004, 0.016)),
                ));
            }
        }
        for (cx, cz) in [
            (BIL_PX + BIL_CUSH + BIL_RAIL * 0.5, -BIL_PZ * 0.62),
            (-(BIL_PX + BIL_CUSH + BIL_RAIL * 0.5), BIL_PZ * 0.62),
        ] {
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(chalk_m.clone()),
                Transform::from_xyz(cx, BIL_RAIL_Y + 0.016, cz)
                    .with_scale(Vec3::new(0.022, 0.02, 0.022)),
            ));
        }

        // 16 numbered/striped balls (`billiards.js:94-98`)
        for n in 0..=15u8 {
            let p = racked_ball_pos(n);
            let ball_m = palette.textured_lit(images, materials, draw_billiards_ball(n, fonts), 0.18);
            g.spawn((
                WorldEntity,
                BilliardsBall {
                    number: n,
                    pos: p,
                    vel: Vec2::ZERO,
                    pocketed: false,
                    drop_t: 0.0,
                },
                Mesh3d(palette.unit_sphere.clone()),
                MeshMaterial3d(ball_m),
                Transform::from_xyz(p.x, BIL_CLOTH_Y + BIL_BALL_R, p.y)
                    .with_scale(Vec3::splat(BIL_BALL_R * 2.0)),
            ));
        }
    });

    // Free-standing round walnut cue stand with 6 cues (`billiards.js:101-123`)
    let shaft_m = palette.mat(materials, "#E2C99A", 0.45, 0.0);
    let wrap_m = palette.mat(materials, "#1C1D21", 0.8, 0.0);
    let butt_a = palette.mat(materials, "#2B2F36", 0.4, 0.0);
    let butt_b = palette.mat(materials, "#7A4A2A", 0.4, 0.0);
    let ring_m = palette.mat(materials, "#C9A227", 0.3, 0.6);
    let fer_m = palette.mat(materials, "#F5F2EA", 0.4, 0.0);

    commands
        .spawn((
            WorldEntity,
            Transform::from_xyz(bx - 0.3, 0.0, bz + 2.25),
            Visibility::default(),
        ))
        .with_children(|r| {
            r.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(walnut.clone()),
                Transform::from_xyz(0.0, 0.03, 0.0).with_scale(Vec3::new(0.36, 0.06, 0.36)),
            ));
            r.spawn((
                WorldEntity,
                Mesh3d(palette.unit_cyl.clone()),
                MeshMaterial3d(walnut.clone()),
                Transform::from_xyz(0.0, 0.53, 0.0).with_scale(Vec3::new(0.05, 1.0, 0.05)),
            ));
            r.spawn((
                WorldEntity,
                Mesh3d(palette.unit_torus.clone()),
                MeshMaterial3d(walnut),
                Transform::from_xyz(0.0, 0.95, 0.0).with_scale(Vec3::new(0.24, 0.04, 0.24)),
            ));
            for k in 0..6 {
                let a = (k as f32 / 6.0) * std::f32::consts::TAU;
                let butt_m = if k % 2 == 1 { butt_b.clone() } else { butt_a.clone() };
                r.spawn((
                    WorldEntity,
                    Transform::from_xyz(a.sin() * 0.13, 0.06, a.cos() * 0.13)
                        .with_rotation(Quat::from_euler(EulerRot::XYZ, a.cos() * 0.02, 0.0, -a.sin() * 0.02)),
                    Visibility::default(),
                ))
                .with_children(|c| {
                    c.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(butt_m),
                        Transform::from_xyz(0.0, 0.075, 0.0).with_scale(Vec3::new(0.036, 0.15, 0.036)),
                    ));
                    c.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(wrap_m.clone()),
                        Transform::from_xyz(0.0, 0.30, 0.0).with_scale(Vec3::new(0.033, 0.30, 0.033)),
                    ));
                    c.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(ring_m.clone()),
                        Transform::from_xyz(0.0, 0.455, 0.0).with_scale(Vec3::new(0.032, 0.012, 0.032)),
                    ));
                    c.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(shaft_m.clone()),
                        Transform::from_xyz(0.0, 0.95, 0.0).with_scale(Vec3::new(0.024, 1.0, 0.024)),
                    ));
                    c.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(fer_m.clone()),
                        Transform::from_xyz(0.0, 1.44, 0.0).with_scale(Vec3::new(0.018, 0.02, 0.018)),
                    ));
                    c.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(chalk_m.clone()),
                        Transform::from_xyz(0.0, 1.454, 0.0).with_scale(Vec3::new(0.018, 0.008, 0.018)),
                    ));
                });
            }
        });
}

fn draw_karaoke_note_glyph(glyph: &str, color_hex: &str, fonts: &mut FontEngine) -> RgbaSurface {
    let mut c = Canvas2d::new(64, 64);
    fonts.draw_text(
        &mut c,
        glyph,
        32.0,
        10.0,
        44.0,
        hex(color_hex),
        TextAlign::Center,
        None,
        true,
        false,
    );
    c.into_surface()
}

#[allow(clippy::too_many_arguments)]
fn spawn_karaoke_booth(
    commands: &mut Commands,
    palette: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    kx: f32,
    kz: f32,
    kry: f32,
) {
    const HX: f32 = 0.60;
    const HZ: f32 = 0.62;
    const TOP: f32 = 2.20;
    const H: f32 = TOP - 0.07;
    const MID_Y: f32 = 0.07 + H * 0.5;
    const DW: f32 = 0.60;

    let frame = palette.mat(materials, "#1D1F26", 0.35, 0.5);
    let felt = palette.mat(materials, "#3B2A5C", 0.95, 0.0);
    let base = palette.mat(materials, "#24222A", 0.6, 0.0);
    let floor_m = palette.mat(materials, "#141418", 0.3, 0.2);
    let roof_cap = palette.mat(materials, "#E6DDF5", 0.6, 0.0);
    let glass = palette.glass_front(materials, "#D7E6F5", 0.14, 0.05, 0.30);
    let ceil_mat = palette.owned_emissive(materials, "#B98CFF", 1.3);
    let led_mat = palette.owned_emissive(materials, "#FF4FB0", 1.9);
    let bezel_m = palette.mat(materials, "#0C0D10", 0.3, 0.1);
    let spk_m = palette.mat(materials, "#17181C", 0.5, 0.0);
    let cone_m = palette.mat(materials, "#2C2E35", 0.4, 0.4);
    let shelf_m = palette.mat(materials, "#2A2530", 0.5, 0.0);
    let mic_body = palette.mat(materials, "#1C1D21", 0.5, 0.0);
    let mic_grille = palette.mat(materials, "#AEB4BC", 0.45, 0.6);
    let hp_m = palette.mat(materials, "#F2F2F4", 0.5, 0.0);
    let cushion_m = palette.mat(materials, "#C2477F", 0.85, 0.0);
    let chrome = palette.mat(materials, "#C9CDD3", 0.25, 0.7);

    let band_m = palette.textured_unlit_screen(images, materials, draw_karaoke_band("KARAOKE", fonts));
    let qr_m = palette.textured_unlit_alpha(images, materials, draw_karaoke_qr_badge(fonts));
    let ktv_scr = palette.textured_unlit_screen(
        images,
        materials,
        draw_karaoke_screen_live(fonts, &KaraokeScreenStage::Idle { phase: 0.0 }, "en"),
    );
    let note_tex_a = palette.upload_surface(images, draw_karaoke_note_glyph("♪", "#FF7AC6", fonts));
    let note_tex_b = palette.upload_surface(images, draw_karaoke_note_glyph("♫", "#74D7FF", fonts));
    let note_mats: [Handle<StandardMaterial>; 4] = std::array::from_fn(|s| {
        let tex = if s % 2 == 0 {
            note_tex_a.clone()
        } else {
            note_tex_b.clone()
        };
        palette.add_owned_material(
            materials,
            StandardMaterial {
                base_color_texture: Some(tex),
                base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                ..default()
            },
        )
    });

    let mut door_pivot_id = Entity::PLACEHOLDER;
    let mut mic_ids = [Entity::PLACEHOLDER; 2];
    let mut note_ids = [Entity::PLACEHOLDER; 4];
    let root = commands
        .spawn((
            WorldEntity,
            InteractiveProp::new("karaoke", "lounge", "Karaoke Booth"),
            Transform::from_xyz(kx, 0.0, kz).with_rotation(Quat::from_rotation_y(kry)),
            Visibility::default(),
        ))
        .with_children(|g| {
            // Base, interior floor, roof, lavender roof cap, ceiling panel (`karaoke.js:36-41`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(base.clone()),
                Transform::from_xyz(0.0, 0.035, 0.0)
                    .with_scale(Vec3::new(HX * 2.0 + 0.06, 0.07, HZ * 2.0 + 0.06)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(floor_m),
                Transform::from_xyz(0.0, 0.076, 0.0)
                    .with_scale(Vec3::new(HX * 2.0 - 0.08, 0.012, HZ * 2.0 - 0.08)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(frame.clone()),
                Transform::from_xyz(0.0, TOP + 0.04, 0.0)
                    .with_scale(Vec3::new(HX * 2.0 + 0.08, 0.08, HZ * 2.0 + 0.08)),
                bevy::pbr::NotShadowCaster,
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(roof_cap),
                Transform::from_xyz(0.0, TOP + 0.085, 0.0)
                    .with_scale(Vec3::new(HX * 2.0 - 0.02, 0.012, HZ * 2.0 - 0.02)),
                bevy::pbr::NotShadowCaster,
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(ceil_mat.clone()),
                Transform::from_xyz(0.0, TOP - 0.006, 0.0)
                    .with_scale(Vec3::new(HX * 2.0 - 0.30, 0.012, HZ * 2.0 - 0.30)),
                bevy::pbr::NotShadowCaster,
            ));
            // Perimeter magenta LED strips (`karaoke.js:43-46`)
            for y in [TOP + 0.003, 0.074] {
                for sz in [-1.0_f32, 1.0] {
                    g.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(led_mat.clone()),
                        Transform::from_xyz(0.0, y, sz * (HZ + 0.045))
                            .with_scale(Vec3::new(HX * 2.0 + 0.09, 0.018, 0.012)),
                        bevy::pbr::NotShadowCaster,
                    ));
                }
                for sx in [-1.0_f32, 1.0] {
                    g.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(led_mat.clone()),
                        Transform::from_xyz(sx * (HX + 0.045), y, 0.0)
                            .with_scale(Vec3::new(0.012, 0.018, HZ * 2.0 + 0.09)),
                        bevy::pbr::NotShadowCaster,
                    ));
                }
            }
            // 4 corner posts (`karaoke.js:47`)
            for sx in [-1.0_f32, 1.0] {
                for sz in [-1.0_f32, 1.0] {
                    g.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(frame.clone()),
                        Transform::from_xyz(sx * HX, MID_Y, sz * HZ)
                            .with_scale(Vec3::new(0.06, H, 0.06)),
                    ));
                }
            }

            // Back acoustic felt wall + TV screen + scrolling lyric bar (`karaoke.js:50-54`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(felt.clone()),
                Transform::from_xyz(0.0, MID_Y, -HZ + 0.03)
                    .with_scale(Vec3::new(HX * 2.0 - 0.06, H, 0.05)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(bezel_m),
                Transform::from_xyz(0.0, 1.42, -HZ + 0.07).with_scale(Vec3::new(0.82, 0.50, 0.035)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(ktv_scr.clone()),
                Transform::from_xyz(0.0, 1.42, -HZ + 0.089).with_scale(Vec3::new(0.76, 0.43, 1.0)),
            ));
            for (s, nm) in note_mats.iter().enumerate() {
                note_ids[s] = g
                    .spawn((
                        WorldEntity,
                        KaraokeNoteSprite { slot: s },
                        Mesh3d(palette.unit_plane.clone()),
                        MeshMaterial3d(nm.clone()),
                        Transform::from_xyz(0.0, 2.35, 0.0).with_scale(Vec3::splat(0.24)),
                        Visibility::Hidden,
                    ))
                    .id();
            }

            // Dual wall speakers (`karaoke.js:55-58`)
            for sx in [-1.0_f32, 1.0] {
                g.spawn((
                    WorldEntity,
                    KaraokeSpeaker,
                    Transform::from_xyz(sx * 0.49, 1.42, -HZ + 0.10),
                    Visibility::default(),
                ))
                .with_children(|sp| {
                    sp.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(spk_m.clone()),
                        Transform::from_scale(Vec3::new(0.11, 0.32, 0.08)),
                    ));
                    for (cy, d) in [(0.08_f32, 0.052_f32), (-0.07, 0.080)] {
                        sp.spawn((
                            WorldEntity,
                            Mesh3d(palette.unit_cyl.clone()),
                            MeshMaterial3d(cone_m.clone()),
                            Transform::from_xyz(0.0, cy, 0.041)
                                .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
                                .with_scale(Vec3::new(d, 0.01, d)),
                        ));
                    }
                });
            }

            // Shelf + 2 handheld mics (`karaoke.js:59-66`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(shelf_m),
                Transform::from_xyz(0.0, 0.98, -HZ + 0.12).with_scale(Vec3::new(0.56, 0.03, 0.14)),
            ));
            for (idx, mx) in [-0.12_f32, 0.12].into_iter().enumerate() {
                mic_ids[idx] = g
                    .spawn((
                        WorldEntity,
                        KaraokeMic,
                        Transform::from_xyz(mx, 1.01, -HZ + 0.12)
                            .with_rotation(Quat::from_rotation_z(FRAC_PI_2 - 0.1)),
                        Visibility::Inherited,
                    ))
                    .with_children(|m| {
                    m.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(mic_body.clone()),
                        Transform::from_scale(Vec3::new(0.030, 0.13, 0.030)),
                    ));
                    m.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_sphere.clone()),
                        MeshMaterial3d(mic_grille.clone()),
                        Transform::from_xyz(0.0, 0.09, 0.0).with_scale(Vec3::splat(0.062)),
                    ));
                    })
                    .id();
            }

            // Hanging headphones on wall hook (`karaoke.js:67-70`)
            g.spawn((
                WorldEntity,
                Transform::from_xyz(-0.48, 1.0, -HZ + 0.08),
                Visibility::default(),
            ))
            .with_children(|hp| {
                hp.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_cyl.clone()),
                    MeshMaterial3d(frame.clone()),
                    Transform::from_xyz(0.0, 0.05, 0.0)
                        .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
                        .with_scale(Vec3::new(0.016, 0.05, 0.016)),
                ));
                hp.spawn((
                    WorldEntity,
                    Mesh3d(palette.bag_handle_mesh.clone()),
                    MeshMaterial3d(hp_m.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.04).with_scale(Vec3::splat(1.75)),
                ));
                for sx in [-1.0_f32, 1.0] {
                    hp.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(hp_m.clone()),
                        Transform::from_xyz(sx * 0.07, -0.01, 0.04)
                            .with_rotation(Quat::from_rotation_z(FRAC_PI_2))
                            .with_scale(Vec3::new(0.07, 0.025, 0.07)),
                    ));
                }
            });

            // Felt side wall (+x) + cushioned bench (`karaoke.js:73-75`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(felt.clone()),
                Transform::from_xyz(HX - 0.03, MID_Y, 0.0)
                    .with_scale(Vec3::new(0.05, H, HZ * 2.0 - 0.06)),
            ));
            g.spawn((
                WorldEntity,
                KaraokeBench,
                Transform::from_xyz(HX - 0.20, 0.0, 0.04),
                Visibility::default(),
            ))
            .with_children(|b| {
                b.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(base),
                    Transform::from_xyz(0.0, 0.26, 0.0)
                        .with_scale(Vec3::new(0.30, 0.38, HZ * 2.0 - 0.30)),
                ));
                b.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(cushion_m),
                    Transform::from_xyz(0.0, 0.48, 0.0)
                        .with_scale(Vec3::new(0.32, 0.08, HZ * 2.0 - 0.28)),
                ));
            });

            // Glass side wall (-x) + kick panel + rails + KARAOKE marquee + QR price (`karaoke.js:78-89`)
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(felt.clone()),
                Transform::from_xyz(-HX, 0.245, 0.0)
                    .with_scale(Vec3::new(0.04, 0.35, HZ * 2.0 - 0.06)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(glass.clone()),
                Transform::from_xyz(-HX, 1.17, 0.0)
                    .with_scale(Vec3::new(0.012, 1.48, HZ * 2.0 - 0.06)),
                bevy::pbr::NotShadowCaster,
            ));
            for y in [0.42_f32, 1.92] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(frame.clone()),
                    Transform::from_xyz(-HX, y, 0.0).with_scale(Vec3::new(0.05, 0.04, HZ * 2.0)),
                ));
            }
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(frame.clone()),
                Transform::from_xyz(-HX - 0.026, 2.05, 0.0)
                    .with_scale(Vec3::new(0.02, 0.24, HZ * 2.0 - 0.06)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(band_m.clone()),
                Transform::from_xyz(-HX - 0.042, 2.05, 0.0)
                    .with_rotation(Quat::from_rotation_y(-FRAC_PI_2))
                    .with_scale(Vec3::new(HZ * 2.0 - 0.10, 0.20, 1.0)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(qr_m),
                Transform::from_xyz(-HX - 0.010, 0.62, 0.30)
                    .with_rotation(Quat::from_rotation_y(-FRAC_PI_2))
                    .with_scale(Vec3::new(0.30, 0.15, 1.0)),
            ));

            // Door side (+z): jambs, header, KARAOKE band, hinged glass door pivot (`karaoke.js:92-103`)
            for sx in [-1.0_f32, 1.0] {
                g.spawn((
                    WorldEntity,
                    Mesh3d(palette.unit_box.clone()),
                    MeshMaterial3d(felt.clone()),
                    Transform::from_xyz(sx * (HX + DW * 0.5 + 0.02) * 0.5, MID_Y, HZ - 0.03)
                        .with_scale(Vec3::new((HX * 2.0 - DW) * 0.5 - 0.04, H, 0.05)),
                ));
            }
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_box.clone()),
                MeshMaterial3d(felt),
                Transform::from_xyz(0.0, TOP - 0.11, HZ - 0.03)
                    .with_scale(Vec3::new(DW + 0.04, 0.22, 0.05)),
            ));
            g.spawn((
                WorldEntity,
                Mesh3d(palette.unit_plane.clone()),
                MeshMaterial3d(band_m),
                Transform::from_xyz(0.0, 2.08, HZ + 0.006)
                    .with_scale(Vec3::new(HX * 2.0 - 0.10, 0.20, 1.0)),
            ));

            door_pivot_id = g
                .spawn((
                    WorldEntity,
                    KaraokeDoorPivot,
                    Transform::from_xyz(DW * 0.5, 0.0, HZ - 0.02),
                    Visibility::default(),
                ))
                .with_children(|d| {
                    d.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(frame.clone()),
                        Transform::from_xyz(-0.018, 1.06, 0.0)
                            .with_scale(Vec3::new(0.035, 1.98, 0.035)),
                    ));
                    d.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(frame.clone()),
                        Transform::from_xyz(-DW + 0.018, 1.06, 0.0)
                            .with_scale(Vec3::new(0.035, 1.98, 0.035)),
                    ));
                    for y in [0.09_f32, 2.03] {
                        d.spawn((
                            WorldEntity,
                            Mesh3d(palette.unit_box.clone()),
                            MeshMaterial3d(frame.clone()),
                            Transform::from_xyz(-DW * 0.5, y, 0.0)
                                .with_scale(Vec3::new(DW, 0.04, 0.035)),
                        ));
                    }
                    d.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_box.clone()),
                        MeshMaterial3d(glass),
                        Transform::from_xyz(-DW * 0.5, 1.06, 0.0)
                            .with_scale(Vec3::new(DW - 0.04, 1.90, 0.01)),
                        bevy::pbr::NotShadowCaster,
                    ));
                    d.spawn((
                        WorldEntity,
                        Mesh3d(palette.unit_cyl.clone()),
                        MeshMaterial3d(chrome.clone()),
                        Transform::from_xyz(-DW + 0.07, 1.05, 0.045)
                            .with_scale(Vec3::new(0.024, 0.50, 0.024)),
                    ));
                    for y in [1.0_f32, 1.1] {
                        d.spawn((
                            WorldEntity,
                            Mesh3d(palette.unit_box.clone()),
                            MeshMaterial3d(chrome.clone()),
                            Transform::from_xyz(-DW + 0.07, y, 0.025)
                                .with_scale(Vec3::new(0.012, 0.012, 0.04)),
                        ));
                    }
                })
                .id();
        })
        .id();

    commands.entity(root).insert(KaraokeBooth {
        door_pivot: door_pivot_id,
        door_open: 0.0,
        target_open: 0.0,
        led_mat,
        ceil_mat,
        screen_mat: ktv_scr,
        mic_ents: mic_ids,
        note_ents: note_ids,
        note_mats,
        last_draw_t: -10.0,
    });
}

/* ---------- Live Animation System (zero-allocation in-place buffer updates) ---------- */

#[derive(SystemParam)]
pub struct BilliardsRunParams<'w, 's> {
    tbl_q: Query<'w, 's, &'static mut BilliardsTable>,
    balls_q: Query<
        'w,
        's,
        (&'static mut BilliardsBall, &'static mut Transform, &'static mut Visibility),
        (Without<BilliardsAimGuide>, Without<BilliardsAimGhost>),
    >,
    guide_q: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Visibility),
        (
            With<BilliardsAimGuide>,
            Without<BilliardsBall>,
            Without<BilliardsAimGhost>,
            Without<KaraokeDoorPivot>,
            Without<KaraokeLyricBar>,
        ),
    >,
    ghost_q: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Visibility),
        (
            With<BilliardsAimGhost>,
            Without<BilliardsBall>,
            Without<BilliardsAimGuide>,
            Without<KaraokeDoorPivot>,
            Without<KaraokeLyricBar>,
        ),
    >,
}

#[derive(SystemParam)]
pub struct LeisureScreenParams<'w, 's> {
    wall_tv_q: Query<'w, 's, &'static mut WallTv>,
    game_tv_q: Query<'w, 's, &'static mut GameTv>,
    ambilight_q: Query<'w, 's, &'static mut PointLight, With<GameTvAmbilight>>,
    arcade_q: Query<'w, 's, &'static mut ArcadeCabinet>,
}

#[derive(SystemParam)]
pub struct LeisureTelemetryParams<'w, 's> {
    games_state: Option<Res<'w, OfficeGamesState>>,
    server_tel: Option<Res<'w, ServerRackTelemetry>>,
    props_tel: Option<Res<'w, PropsLiveTelemetry>>,
    clock: Option<Res<'w, CastClock>>,
    clock_ov: Option<Res<'w, ClockTimeOverride>>,
    workers_q: Query<'w, 's, &'static LiveSessionWorker>,
}

#[derive(SystemParam)]
pub struct KaraokeRunParams<'w, 's> {
    ktv_q: Query<'w, 's, &'static mut KaraokeBooth>,
    ktv_door_q: Query<
        'w,
        's,
        &'static mut Transform,
        (
            With<KaraokeDoorPivot>,
            Without<BilliardsBall>,
            Without<KaraokeLyricBar>,
            Without<KaraokeNoteSprite>,
            Without<BilliardsAimGuide>,
            Without<BilliardsAimGhost>,
        ),
    >,
    ktv_bar_q: Query<
        'w,
        's,
        (&'static mut KaraokeLyricBar, &'static mut Transform),
        (
            Without<BilliardsBall>,
            Without<KaraokeDoorPivot>,
            Without<KaraokeNoteSprite>,
            Without<BilliardsAimGuide>,
            Without<BilliardsAimGhost>,
        ),
    >,
    ktv_note_q: Query<
        'w,
        's,
        (&'static KaraokeNoteSprite, &'static mut Transform),
        (
            Without<BilliardsBall>,
            Without<KaraokeDoorPivot>,
            Without<KaraokeLyricBar>,
            Without<BilliardsAimGuide>,
            Without<BilliardsAimGhost>,
        ),
    >,
    vis_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            Without<BilliardsBall>,
            Without<BilliardsAimGuide>,
            Without<BilliardsAimGhost>,
            Without<KaraokeBooth>,
            Without<WallTv>,
            Without<GameTv>,
            Without<ArcadeCabinet>,
            Without<BilliardsTable>,
        ),
    >,
}

/// Steps animated leisure props (`WallTv` live 2s stats, standby/active `GameTv`, `ArcadeCabinet`,
/// `BilliardsTable` 16-ball elastic physics, and `KaraokeBooth` door/notes/lyrics) with zero leaks.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn animate_leisure_system(
    time: Res<Time>,
    lighting: Option<Res<LightingState>>,
    mut fp: Option<ResMut<crate::camera::FirstPersonController>>,
    prop_events: Option<Res<Events<PropActivated>>>,
    mut prop_cursor: bevy::prelude::Local<EventCursor<PropActivated>>,
    mut fonts: Option<ResMut<SharedFontEngine>>,
    mut images: Option<ResMut<Assets<Image>>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut screens: LeisureScreenParams,
    tel: LeisureTelemetryParams,
    mut bil: BilliardsRunParams,
    mut ktv_sys: KaraokeRunParams,
) {
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let t = time.elapsed_secs();
    let night = lighting.as_ref().is_some_and(|l| l.night);

    let fp_tv_idx = fp.as_deref_mut().and_then(|c| c.pending_tv_game_index.take());
    let fp_tv_pad = fp.as_deref().and_then(|c| c.pending_tv_pad);
    let fp_bil_shot = fp.as_deref_mut().and_then(|c| c.pending_billiards_shot.take());

    let mut cycle_tv = false;
    let mut wall_tv_clicked = false;
    let mut coin_arcade = false;
    let mut break_billiards = false;
    let mut toggle_karaoke = false;
    if let Some(ev_res) = prop_events.as_deref() {
        for ev in prop_cursor.read(ev_res) {
            if is_game_tv_prop_id(ev.id) {
                cycle_tv = true;
            } else {
                match ev.id {
                    "tv" => wall_tv_clicked = true,
                    "arcade" => coin_arcade = true,
                    "billiards" => break_billiards = true,
                    "karaoke" => toggle_karaoke = true,
                    _ => {}
                }
            }
        }
    }

    // 0. WallTv: throttled 2.0 s dirty-checked live telemetry screen redraw (`tv.js`)
    if !screens.wall_tv_q.is_empty() {
        let mut working = 0usize;
        let mut waiting = 0usize;
        let mut resting = 0usize;
        for w in &tel.workers_q {
            match w.status.as_str() {
                "work" | "busy" | "doing" | "working" => working += 1,
                "wait" | "waiting" => waiting += 1,
                _ => resting += 1,
            }
        }
        let cpu_pct = tel
            .server_tel
            .as_deref()
            .map(|s| (s.cpu_load * 100.0).round().clamp(0.0, 100.0) as u8)
            .unwrap_or(14);
        let ram_pct = tel
            .server_tel
            .as_deref()
            .map(|s| (s.ram_load * 100.0).round().clamp(0.0, 100.0) as u8);
        let ram_critical = ram_pct.is_some_and(|p| p >= 85);
        let clock_hhmm = if let Some(ov) = tel.clock_ov.as_deref() {
            format!("{:02}:{:02}", ov.hour % 24, ov.minute % 60)
        } else if let Some(c) = tel.clock.as_deref() {
            let m = c.minutes;
            format!("{:02}:{:02}", (m / 60) % 24, m % 60)
        } else {
            "16:20".to_owned()
        };
        let dev_alive = tel
            .props_tel
            .as_deref()
            .map(|p| p.dev_servers.iter().filter(|d| d.alive).count())
            .unwrap_or(0);
        let today_summary = station_canvas2d::office_surfaces::format_wall_tv_today(
            (working + waiting) * 6 + dev_alive * 3,
            (working + dev_alive) * 4,
        );
        let mut hasher = DefaultHasher::new();
        clock_hhmm.hash(&mut hasher);
        cpu_pct.hash(&mut hasher);
        ram_pct.hash(&mut hasher);
        working.hash(&mut hasher);
        waiting.hash(&mut hasher);
        resting.hash(&mut hasher);
        dev_alive.hash(&mut hasher);
        night.hash(&mut hasher);
        let snap_hash = hasher.finish();

        for mut wtv in &mut screens.wall_tv_q {
            wtv.timer += dt;
            if wall_tv_clicked {
                wtv.timer = 2.5;
            }
            if wtv.timer >= 2.0 && wtv.last_hash != snap_hash {
                wtv.timer = 0.0;
                if let (Some(shared_f), Some(mats), Some(imgs)) = (
                    fonts.as_deref_mut(),
                    materials.as_deref_mut(),
                    images.as_deref_mut(),
                ) {
                    let fe = shared_f.get_or_init();
                    let mut pulse_30m = [0u32; 30];
                    let active_n = (working + waiting) as u32;
                    for (bi, slot) in pulse_30m.iter_mut().enumerate() {
                        *slot = if active_n > 0 {
                            (active_n + ((bi as u32 * 5 + cpu_pct as u32) % 4)).min(9)
                        } else if bi >= 24 {
                            1
                        } else {
                            0
                        };
                    }
                    let surf = draw_wall_tv_live(
                        fe,
                        &TvStatsInput {
                            title: "AGENTS STATION · LIVE".into(),
                            clock_hhmm: clock_hhmm.clone(),
                            ram_pct,
                            ram_critical,
                            cpu_pct,
                            working,
                            waiting,
                            resting,
                            today_summary: today_summary.clone(),
                            plan_pct: ram_pct,
                            pulse_30m,
                        },
                    );
                    if WorldPalette::update_material_surface(&wtv.screen_mat, mats, imgs, surf) {
                        if let Some(m) = mats.get_mut(&wtv.screen_mat) {
                            let s = if night { 1.35 * 1.25 } else { 1.35 };
                            m.base_color = Color::LinearRgba(LinearRgba::new(s, s, s, 1.0));
                        }
                        wtv.last_hash = snap_hash;
                    }
                }
            }
        }
    }

    // 1. GameTv: standby (`#15171B`, red LED, 0 ambilight, hidden gamepads) when idle; active ~15 Hz when played/clicked
    let games_active = tel.games_state.as_deref().is_some_and(|s| s.gaming_active);
    for mut gtv in &mut screens.game_tv_q {
        if let Some(idx) = fp_tv_idx {
            gtv.preview_active = true;
            let target = match idx % 3 {
                0 => TvGameKind::Football,
                1 => TvGameKind::Racing,
                _ => TvGameKind::Fighting,
            };
            while gtv.sim.kind() != target {
                gtv.sim.cycle_game();
            }
            gtv.accum = 1.0;
        } else if cycle_tv {
            if !gtv.preview_active {
                gtv.preview_active = true;
            } else {
                gtv.sim.cycle_game();
            }
            gtv.accum = 1.0;
        }

        let active = gtv.preview_active || games_active;
        // Tabletop controllers rest visible when idle, hidden while players hold them (`game-tv.js:88-90`)
        let pad_vis = if active {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for pad_ent in gtv.gamepad_ents {
            if let Ok(mut vis) = ktv_sys.vis_q.get_mut(pad_ent)
                && *vis != pad_vis
            {
                *vis = pad_vis;
            }
        }

        if !active {
            if gtv.was_active {
                gtv.was_active = false;
                gtv.sim.fill_standby();
                if let Some(imgs) = images.as_deref_mut()
                    && let Some(img) = imgs.get_mut(&gtv.screen_image)
                    && let Some(data) = img.data.as_mut()
                {
                    let src = gtv.sim.rgba();
                    if data.len() == src.len() {
                        data.copy_from_slice(src);
                    }
                }
            }
            gtv.smooth_rgb = Vec3::ZERO;
            if let Ok(mut pl) = screens.ambilight_q.get_mut(gtv.ambilight) {
                pl.color = Color::srgb(0.05, 0.05, 0.05);
                pl.intensity = 0.0;
            }
            if let Some(mats) = materials.as_deref_mut() {
                if let Some(gm) = mats.get_mut(&gtv.glow_mat) {
                    gm.base_color = Color::srgba(0.37, 0.66, 1.0, 0.0);
                }
                if let Some(pm) = mats.get_mut(&gtv.power_led_mat) {
                    pm.base_color = crate::palette::srgb_hex("#D63A3A");
                    pm.emissive = LinearRgba::new(0.84, 0.23, 0.23, 1.0);
                }
                if let Some(rm) = mats.get_mut(&gtv.router_led_mat) {
                    let blink = if ((t * 4.0) as i32 & 1) == 0 { 1.4 } else { 0.35 };
                    rm.emissive = LinearRgba::new(0.15 * blink, 0.85 * blink, 0.25 * blink, 1.0);
                }
            }
            continue;
        }

        gtv.was_active = true;
        gtv.accum += dt;
        const TV_STEP: f32 = 1.0 / 15.0;
        if gtv.accum >= TV_STEP {
            let step_dt = gtv.accum.min(0.1);
            gtv.accum = 0.0;
            gtv.sim.step_with_input(step_dt, fp_tv_pad, None);
            if let Some(imgs) = images.as_deref_mut()
                && let Some(img) = imgs.get_mut(&gtv.screen_image)
                && let Some(data) = img.data.as_mut()
            {
                let src = gtv.sim.rgba();
                if data.len() == src.len() {
                    data.copy_from_slice(src);
                }
            }
        }
        let dom = gtv.sim.dominant_rgb();
        let target = Vec3::new(dom[0], dom[1], dom[2]);
        let blend = (dt * 6.0).clamp(0.08, 1.0);
        gtv.smooth_rgb = gtv.smooth_rgb.lerp(target, blend);
        let c = gtv.smooth_rgb;
        if let Ok(mut pl) = screens.ambilight_q.get_mut(gtv.ambilight) {
            pl.color = Color::srgb(c.x.clamp(0.05, 1.0), c.y.clamp(0.05, 1.0), c.z.clamp(0.05, 1.0));
            pl.intensity = if night { 3_600.0 } else { 1_450.0 };
        }
        if let Some(mats) = materials.as_deref_mut() {
            if let Some(gm) = mats.get_mut(&gtv.glow_mat) {
                gm.base_color = Color::srgba(c.x, c.y, c.z, if night { 0.65 } else { 0.35 });
            }
            if let Some(pm) = mats.get_mut(&gtv.power_led_mat) {
                pm.base_color = crate::palette::srgb_hex("#3DDC84");
                pm.emissive = LinearRgba::new(0.24 * 1.4, 0.86 * 1.4, 0.52 * 1.4, 1.0);
            }
            if let Some(rm) = mats.get_mut(&gtv.router_led_mat) {
                let blink = if ((t * 4.0) as i32 & 1) == 0 { 1.4 } else { 0.35 };
                rm.emissive = LinearRgba::new(0.15 * blink, 0.85 * blink, 0.25 * blink, 1.0);
            }
        }
    }

    // 2. ArcadeCabinet: throttled ~14 Hz zero-allocation in-place 128×96 texture mutation
    for mut arc in &mut screens.arcade_q {
        if coin_arcade {
            arc.sim.insert_coin();
            arc.accum = 1.0;
        }
        arc.accum += dt;
        const ARC_STEP: f32 = 1.0 / 14.0;
        if arc.accum >= ARC_STEP {
            let step_dt = arc.accum.min(0.1);
            arc.accum = 0.0;
            arc.sim.step(step_dt);
            if let Some(imgs) = images.as_deref_mut()
                && let Some(img) = imgs.get_mut(&arc.screen_image)
                && let Some(data) = img.data.as_mut()
            {
                let src = arc.sim.rgba();
                if data.len() == src.len() {
                    data.copy_from_slice(src);
                }
            }
        }
        if let Some(mats) = materials.as_deref_mut() {
            let mult = if night { 1.5 } else { 1.0 };
            if let Some(mm) = mats.get_mut(&arc.marquee_mat) {
                mm.base_color = Color::srgb(mult, mult, mult);
            }
            if let Some(sm) = mats.get_mut(&arc.screen_mat) {
                let smult = if night { 1.3 } else { 1.0 };
                sm.base_color = Color::srgb(smult, smult, smult);
            }
        }
    }

    // 3. BilliardsTable: interactive break shot + FP cue strike + 16-ball elastic collisions, 3D aim ray & NPC turn
    let mut show_aim_guide = false;
    let aim_dir = fp.as_deref().and_then(|ctrl| {
        if ctrl.active
            && let crate::camera::FirstPersonActivity::PlayingBilliards { aim_yaw, .. } = ctrl.activity
        {
            Some(Vec2::new(aim_yaw.sin(), aim_yaw.cos()).normalize_or_zero())
        } else {
            None
        }
    });
    if let Ok(mut tbl) = bil.tbl_q.single_mut() {
        if aim_dir.is_none() {
            tbl.player_turn = true;
            tbl.npc_waiting = false;
            tbl.npc_delay = 0.0;
        }
        if let Some((shot_dir, power)) = fp_bil_shot {
            tbl.active = true;
            tbl.rack_cooldown = 0.0;
            tbl.player_turn = true;
            tbl.npc_waiting = false;
            let speed = 0.45 + power.clamp(0.05, 1.0) * 2.85;
            let unit = shot_dir.normalize_or_zero();
            for (mut b, mut tf, mut vis) in &mut bil.balls_q {
                if b.number == 0 {
                    b.pocketed = false;
                    b.drop_t = 0.0;
                    b.vel = unit * speed;
                    tf.translation = Vec3::new(b.pos.x, BIL_CLOTH_Y + BIL_BALL_R, b.pos.y);
                    *vis = Visibility::Inherited;
                }
            }
        } else if break_billiards {
            tbl.active = true;
            tbl.rack_cooldown = 0.0;
            tbl.prev_potted = 0;
            for (mut b, mut tf, mut vis) in &mut bil.balls_q {
                b.pos = racked_ball_pos(b.number);
                b.pocketed = false;
                b.drop_t = 0.0;
                b.vel = if b.number == 0 {
                    Vec2::new(0.03, -2.5)
                } else {
                    Vec2::ZERO
                };
                tf.translation = Vec3::new(b.pos.x, BIL_CLOTH_Y + BIL_BALL_R, b.pos.y);
                *vis = Visibility::Inherited;
            }
        } else if tbl.npc_waiting && !tbl.active {
            tbl.npc_delay -= dt;
            if tbl.npc_delay <= 0.0 {
                tbl.npc_waiting = false;
                let mut cue_pos = Vec2::new(0.0, 0.50);
                let mut target_pos: Option<Vec2> = None;
                for (b, _, _) in bil.balls_q.iter() {
                    if b.number == 0 {
                        cue_pos = b.pos;
                    } else if !b.pocketed && target_pos.is_none() {
                        target_pos = Some(b.pos);
                    }
                }
                let npc_dir = target_pos
                    .map(|tp| (tp - cue_pos).normalize_or_zero())
                    .filter(|v| v.length_squared() > 0.1)
                    .unwrap_or(Vec2::new(0.0, -1.0));
                for (mut b, _, _) in &mut bil.balls_q {
                    if b.number == 0 {
                        b.vel = npc_dir * 1.95;
                        break;
                    }
                }
                tbl.active = true;
                tbl.player_turn = false;
            }
        }
        if tbl.active {
            // Fixed 240 Hz sub-stepped pairwise elastic collisions + quaternion ball roll (`billiards.js`)
            let mut state: [(u8, Vec2, Vec2, bool); 16] = [(0, Vec2::ZERO, Vec2::ZERO, true); 16];
            let mut prev_pos: [Vec2; 16] = [Vec2::ZERO; 16];
            let mut count = 0usize;
            for (b, _, _) in bil.balls_q.iter() {
                if (b.number as usize) < 16 {
                    state[b.number as usize] = (b.number, b.pos, b.vel, b.pocketed);
                    prev_pos[b.number as usize] = b.pos;
                    count += 1;
                }
            }
            if count == 16 && dt > 0.0 {
                let steps = ((dt * 240.0).ceil() as usize).clamp(1, 24);
                let sub_dt = dt / steps as f32;
                let damp = (1.0 - 1.15 * sub_dt).max(0.0);
                let lim_x = BIL_PX - BIL_BALL_R;
                let lim_z = BIL_PZ - BIL_BALL_R;
                let min_d = BIL_BALL_R * 2.0;
                for _ in 0..steps {
                    for s in &mut state {
                        if s.3 {
                            continue;
                        }
                        s.1 += s.2 * sub_dt;
                        s.2 *= damp;
                        if s.2.length_squared() < 0.0004 {
                            s.2 = Vec2::ZERO;
                        }
                        // Check pocket drop
                        for &(px, pz, pr) in &POCKET_SPECS {
                            if s.1.distance(Vec2::new(px, pz)) < pr {
                                if s.0 == 0 {
                                    // Scratch: respot cue ball
                                    s.1 = Vec2::new(0.0, 0.50);
                                    s.2 = Vec2::ZERO;
                                } else {
                                    s.1 = Vec2::new(px, pz);
                                    s.3 = true;
                                    s.2 = Vec2::ZERO;
                                }
                                break;
                            }
                        }
                        if s.3 {
                            continue;
                        }
                        if s.1.x < -lim_x {
                            s.1.x = -lim_x;
                            s.2.x = s.2.x.abs() * 0.82;
                        } else if s.1.x > lim_x {
                            s.1.x = lim_x;
                            s.2.x = -s.2.x.abs() * 0.82;
                        }
                        if s.1.y < -lim_z {
                            s.1.y = -lim_z;
                            s.2.y = s.2.y.abs() * 0.82;
                        } else if s.1.y > lim_z {
                            s.1.y = lim_z;
                            s.2.y = -s.2.y.abs() * 0.82;
                        }
                    }
                    for i in 0..16 {
                        if state[i].3 {
                            continue;
                        }
                        for j in (i + 1)..16 {
                            if state[j].3 {
                                continue;
                            }
                            let delta = state[j].1 - state[i].1;
                            let dist = delta.length();
                            if dist > 1e-5 && dist < min_d {
                                let n = delta / dist;
                                let overlap = (min_d - dist) * 0.5;
                                state[i].1 -= n * overlap;
                                state[j].1 += n * overlap;
                                let rel = (state[i].2 - state[j].2).dot(n);
                                if rel > 0.0 {
                                    let imp = n * rel * 0.94;
                                    state[i].2 -= imp;
                                    state[j].2 += imp;
                                }
                            }
                        }
                    }
                }
                let mut any_moving = false;
                let mut potted_count = 0u32;
                for (mut b, mut tf, mut vis) in &mut bil.balls_q {
                    let idx = b.number as usize;
                    let s = state[idx];
                    let moved = s.1 - prev_pos[idx];
                    b.pos = s.1;
                    b.vel = s.2;
                    b.pocketed = s.3;
                    if b.number > 0 && b.pocketed {
                        potted_count += 1;
                    }
                    if !b.pocketed && b.vel.length_squared() > 0.0004 {
                        any_moving = true;
                        tf.rotation = integrate_ball_roll(tf.rotation, b.vel, dt, BIL_BALL_R);
                    } else if !b.pocketed && moved.length_squared() > 1e-9 {
                        tf.rotation = integrate_ball_roll(tf.rotation, moved / dt, dt, BIL_BALL_R);
                    }
                    if b.pocketed {
                        if b.drop_t < 1.0 {
                            b.drop_t = (b.drop_t + dt / 0.3).min(1.0);
                            any_moving = true;
                            tf.translation = Vec3::new(
                                b.pos.x,
                                BIL_CLOTH_Y + BIL_BALL_R - b.drop_t * 0.12,
                                b.pos.y,
                            );
                            *vis = Visibility::Inherited;
                        } else {
                            *vis = Visibility::Hidden;
                        }
                    } else {
                        b.drop_t = 0.0;
                        tf.translation = Vec3::new(b.pos.x, BIL_CLOTH_Y + BIL_BALL_R, b.pos.y);
                        *vis = Visibility::Inherited;
                    }
                }
                if let Some(ctrl) = fp.as_deref_mut()
                    && let crate::camera::FirstPersonActivity::PlayingBilliards { ref mut potted, .. } = ctrl.activity
                {
                    *potted = potted_count;
                }
                if !any_moving {
                    tbl.active = false;
                    let scored = potted_count > tbl.prev_potted;
                    tbl.prev_potted = potted_count;
                    if aim_dir.is_some() {
                        if tbl.player_turn && !scored && potted_count < 15 {
                            tbl.npc_waiting = true;
                            tbl.npc_delay = 0.85;
                        } else {
                            tbl.player_turn = true;
                        }
                    } else {
                        tbl.player_turn = true;
                    }
                }
            }
        } else if let Some(dir) = aim_dir
            && tbl.player_turn
            && !tbl.npc_waiting
            && dir.length_squared() > 0.1
        {
            // Compute white cue ball raycast distance to nearest ball or cushion (`billiards.js:drawGuide`)
            let mut balls_pos = [Vec2::ZERO; 16];
            let mut balls_ok = [false; 16];
            for (b, _, _) in bil.balls_q.iter() {
                if (b.number as usize) < 16 {
                    balls_pos[b.number as usize] = b.pos;
                    balls_ok[b.number as usize] = !b.pocketed;
                }
            }
            if balls_ok[0] {
                let c = balls_pos[0];
                let d2 = (2.0 * BIL_BALL_R) * (2.0 * BIL_BALL_R);
                let mut t_hit = 3.0_f32;
                for j in 1..16 {
                    if !balls_ok[j] {
                        continue;
                    }
                    let o = balls_pos[j] - c;
                    let along = o.dot(dir);
                    if along <= 0.0 {
                        continue;
                    }
                    let off2 = o.length_squared() - along * along;
                    if off2 >= d2 {
                        continue;
                    }
                    t_hit = t_hit.min(along - (d2 - off2).max(0.0).sqrt());
                }
                let lim_x = BIL_PX - BIL_BALL_R;
                let lim_z = BIL_PZ - BIL_BALL_R;
                if dir.x.abs() > 1e-5 {
                    t_hit = t_hit.min(((if dir.x > 0.0 { lim_x } else { -lim_x }) - c.x) / dir.x);
                }
                if dir.y.abs() > 1e-5 {
                    t_hit = t_hit.min(((if dir.y > 0.0 { lim_z } else { -lim_z }) - c.y) / dir.y);
                }
                t_hit = t_hit.max(0.04);
                let end = c + dir * t_hit;
                let mid = c + dir * (t_hit * 0.5);
                let yaw_guide = dir.x.atan2(dir.y);
                for (mut gtf, mut gvis) in &mut bil.guide_q {
                    gtf.translation = Vec3::new(mid.x, BIL_CLOTH_Y + 0.005, mid.y);
                    gtf.rotation = Quat::from_rotation_y(yaw_guide);
                    gtf.scale = Vec3::new(0.006, 0.003, t_hit);
                    *gvis = Visibility::Inherited;
                }
                for (mut rtf, mut rvis) in &mut bil.ghost_q {
                    rtf.translation = Vec3::new(end.x, BIL_CLOTH_Y + 0.006, end.y);
                    *rvis = Visibility::Inherited;
                }
                show_aim_guide = true;
            }
        }
    }
    if !show_aim_guide {
        for (_, mut gvis) in &mut bil.guide_q {
            *gvis = Visibility::Hidden;
        }
        for (_, mut rvis) in &mut bil.ghost_q {
            *rvis = Visibility::Hidden;
        }
    }

    // 4. KaraokeBooth: +1.25 rad door swing + hidden idle mics + floating ♪/♫ sprites + live 512×288 screen
    let ktv_stage_enum = tel
        .games_state
        .as_deref()
        .map(|s| s.karaoke_stage)
        .unwrap_or(KaraokeStage::Idle);
    let ktv_song_idx = tel
        .games_state
        .as_deref()
        .map(|s| s.karaoke_song_index)
        .unwrap_or(0);
    let ktv_elapsed = tel
        .games_state
        .as_deref()
        .map(|s| s.karaoke_elapsed)
        .unwrap_or(0.0);
    let ktv_score = tel
        .games_state
        .as_deref()
        .and_then(|s| s.karaoke_last_score)
        .unwrap_or(92);

    for mut ktv in &mut ktv_sys.ktv_q {
        if toggle_karaoke {
            ktv.target_open = if ktv.target_open > 0.2 { 0.0 } else { 1.25 };
        }
        ktv.door_open += (ktv.target_open - ktv.door_open) * (dt * 6.0).min(1.0);
        if let Ok(mut dtf) = ktv_sys.ktv_door_q.get_mut(ktv.door_pivot) {
            dtf.rotation = Quat::from_rotation_y(-ktv.door_open);
        }

        // Shelf mics rest on shelf when idle, hidden only while singers hold them (`karaoke.js:60-66`)
        let singing = ktv_stage_enum == KaraokeStage::Singing;
        let mic_vis = if singing {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for m_ent in ktv.mic_ents {
            if let Ok(mut mv) = ktv_sys.vis_q.get_mut(m_ent)
                && *mv != mic_vis
            {
                *mv = mic_vis;
            }
        }
        let note_vis = if singing {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for (slot, n_ent) in ktv.note_ents.iter().copied().enumerate() {
            if let Ok(mut nv) = ktv_sys.vis_q.get_mut(n_ent)
                && *nv != note_vis
            {
                *nv = note_vis;
            }
            let u = (t * 0.45 + slot as f32 * 0.25).fract();
            if singing
                && let Ok((_, mut ntf)) = ktv_sys.ktv_note_q.get_mut(n_ent)
            {
                let a = t * 1.4 + slot as f32 * FRAC_PI_2;
                ntf.translation = Vec3::new(a.cos() * 0.34, 2.35 + u * 0.9, a.sin() * 0.30);
                ntf.scale = Vec3::splat(0.22 + 0.06 * (1.0 - u));
            }
            if let Some(mats) = materials.as_deref_mut()
                && let Some(nm) = mats.get_mut(&ktv.note_mats[slot])
            {
                let alpha = if singing { (1.0 - u) * 0.85 } else { 0.0 };
                nm.base_color = Color::srgba(1.0, 1.0, 1.0, alpha);
            }
        }

        if (t - ktv.last_draw_t).abs() >= 0.25
            && let (Some(shared_f), Some(mats), Some(imgs)) = (
                fonts.as_deref_mut(),
                materials.as_deref_mut(),
                images.as_deref_mut(),
            )
        {
            ktv.last_draw_t = t;
            let song = &KARAOKE_SONGS[ktv_song_idx % KARAOKE_SONGS.len()];
            let stage_data = match ktv_stage_enum {
                KaraokeStage::Idle if ktv.target_open > 0.2 => KaraokeScreenStage::Menu {
                    titles: KARAOKE_SONGS.iter().map(|s| s.title_en.to_owned()).collect(),
                    selected: ktv_song_idx % KARAOKE_SONGS.len(),
                },
                KaraokeStage::Idle => KaraokeScreenStage::Idle { phase: t },
                KaraokeStage::WalkIn => KaraokeScreenStage::Menu {
                    titles: KARAOKE_SONGS.iter().map(|s| s.title_en.to_owned()).collect(),
                    selected: ktv_song_idx % KARAOKE_SONGS.len(),
                },
                KaraokeStage::Singing => {
                    let words: Vec<String> = song.lyrics_en[0]
                        .split_whitespace()
                        .map(|w| w.to_owned())
                        .collect();
                    let wc = words.len().max(1) as f32;
                    let prog = (ktv_elapsed / 18.0).clamp(0.0, 1.0);
                    KaraokeScreenStage::Singing {
                        title: song.title_en.to_owned(),
                        singer: "Soloists".to_owned(),
                        words,
                        active_word: prog * wc,
                        song_progress: prog,
                        night,
                        lead_dots: ((ktv_elapsed * 2.0) as u8 % 4),
                    }
                }
                KaraokeStage::Scored => KaraokeScreenStage::Scored {
                    score: ktv_score as u32,
                    title: song.title_en.to_owned(),
                    lang: "en".to_owned(),
                },
            };
            let surf = draw_karaoke_screen_live(shared_f.get_or_init(), &stage_data, "en");
            WorldPalette::update_material_surface(&ktv.screen_mat, mats, imgs, surf);
        }

        let pulse = 0.85 + 0.15 * (t * 2.6).sin();
        let boost = if night { 2.2 } else { 1.4 } * pulse;
        if let Some(mats) = materials.as_deref_mut() {
            if let Some(lm) = mats.get_mut(&ktv.led_mat) {
                lm.emissive = LinearRgba::new(1.0 * boost, 0.22 * boost, 0.65 * boost, 1.0);
            }
            if let Some(cm) = mats.get_mut(&ktv.ceil_mat) {
                let hue = 0.5 + 0.5 * (t * 0.9).sin();
                cm.emissive = LinearRgba::new(
                    (0.55 + 0.4 * hue) * boost * 0.7,
                    0.35 * boost * 0.7,
                    (0.95 - 0.3 * hue) * boost * 0.7,
                    1.0,
                );
            }
        }
    }
    for (mut bar, mut tf) in &mut ktv_sys.ktv_bar_q {
        bar.phase = (bar.phase + dt * 0.22) % 1.0;
        let fill = 0.08 + bar.phase * 0.54;
        tf.scale.x = fill;
        tf.translation.x = -0.31 + fill * 0.5;
    }
    let _ = (PI, TAU);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrops::BackdropKind;
    use crate::chibi::ChibiLook;
    use crate::layout::OfficeLayout;
    use crate::spawn_full_office_world;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn wall_tv_click_does_not_toggle_game_tv_and_standby_karaoke_hides_mics() {
        assert!(!is_game_tv_prop_id("tv"), "server WallTv id 'tv' must never match GameTv");
        assert!(is_game_tv_prop_id("gametv"));
        assert!(is_game_tv_prop_id("game-tv"));

        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<Image>::default())
            .insert_resource(SharedFontEngine::new(assets_dir.clone()))
            .insert_resource(OfficeGamesState::default())
            .add_event::<PropActivated>()
            .add_systems(Update, animate_leisure_system);
        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut sf: Mut<SharedFontEngine>| {
                        let fonts = sf.get_or_init();
                        let mut cmds = world.commands();
                        spawn_full_office_world(
                            &mut cmds,
                            &mut meshes,
                            &mut mats,
                            &mut imgs,
                            fonts,
                            &assets_dir,
                            OfficeLayout::Pro,
                            BackdropKind::City,
                            ChibiLook::Pixar,
                            false,
                        );
                    });
                });
            });
        });
        app.update();

        let (screen_img, ambi_ent, pads) = {
            let gtv = app.world_mut().query::<&GameTv>().single(app.world()).unwrap();
            (gtv.screen_image.clone(), gtv.ambilight, gtv.gamepad_ents)
        };
        assert_eq!(app.world().get::<PointLight>(ambi_ent).unwrap().intensity, 0.0);
        for p in pads {
            assert_eq!(*app.world().get::<Visibility>(p).unwrap(), Visibility::Inherited);
        }
        let px0 = app.world().resource::<Assets<Image>>().get(&screen_img).unwrap().data.as_ref().unwrap()[0..4].to_vec();
        assert_eq!(px0, vec![0x15, 0x17, 0x1B, 0xFF]);

        // Idle karaoke shows both shelf mics and hides floating note sprites
        for (mic_v,) in app.world_mut().query_filtered::<(&Visibility,), With<KaraokeMic>>().iter(app.world()) {
            assert_eq!(*mic_v, Visibility::Inherited);
        }
        for (note_v,) in app.world_mut().query_filtered::<(&Visibility,), With<KaraokeNoteSprite>>().iter(app.world()) {
            assert_eq!(*note_v, Visibility::Hidden);
        }

        // Clicking WallTv ("tv") must leave GameTv completely in standby
        app.world_mut().send_event(PropActivated { id: "tv", place: "server", label: "TV" });
        for _ in 0..4 {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(80));
            app.update();
        }
        assert_eq!(app.world().get::<PointLight>(ambi_ent).unwrap().intensity, 0.0);
        for p in pads {
            assert_eq!(*app.world().get::<Visibility>(p).unwrap(), Visibility::Inherited);
        }

        // Clicking GameTv wakes it up and hides tabletop controllers (picked up by players)
        app.world_mut().send_event(PropActivated { id: "game-tv", place: "lounge", label: "Console TV" });
        for _ in 0..4 {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(80));
            app.update();
        }
        assert!(app.world().get::<PointLight>(ambi_ent).unwrap().intensity > 0.0);
        for p in pads {
            assert_eq!(*app.world().get::<Visibility>(p).unwrap(), Visibility::Hidden);
        }
    }

    #[test]
    fn cozy_has_zero_microwaves_and_billiards_balls_roll_without_nan() {
        assert!(!crate::props_detail::microwave::should_spawn_microwaves(OfficeLayout::Cozy));
        assert!(crate::props_detail::microwave::should_spawn_microwaves(OfficeLayout::Pro));
        let q0 = Quat::IDENTITY;
        let q1 = integrate_ball_roll(q0, Vec2::new(1.2, 0.0), 1.0 / 240.0, 0.028);
        assert!(q1.angle_between(q0) > 0.05 && !q1.is_nan());
        let q_still = integrate_ball_roll(q1, Vec2::ZERO, 1.0 / 60.0, 0.028);
        assert!(!q_still.is_nan());
    }

    #[test]
    fn karaoke_roof_has_not_shadow_caster_and_mics_visible_when_idle() {
        let mut app = crate::tests::minimal_3d_test_app(OfficeLayout::Pro);
        app.update();

        let ktv_ent = app
            .world_mut()
            .query_filtered::<Entity, With<KaraokeBooth>>()
            .single(app.world())
            .expect("Pro must spawn KaraokeBooth");
        let children: Vec<Entity> = app
            .world()
            .get::<Children>(ktv_ent)
            .expect("KaraokeBooth children")
            .iter()
            .collect();
        let mut roof_no_shadow = false;
        for child in children {
            if let Some(tf) = app.world().get::<Transform>(child)
                && (tf.translation.y - 2.24).abs() < 0.05
                && tf.scale.x > 1.0
            {
                roof_no_shadow = app.world().get::<bevy::pbr::NotShadowCaster>(child).is_some();
            }
        }
        assert!(roof_no_shadow, "Karaoke roof must carry NotShadowCaster");

        let mut mic_count = 0usize;
        for vis in app
            .world_mut()
            .query_filtered::<&Visibility, With<KaraokeMic>>()
            .iter(app.world())
        {
            assert_eq!(
                *vis,
                Visibility::Inherited,
                "Karaoke shelf mics must be visible when booth is idle"
            );
            mic_count += 1;
        }
        assert_eq!(mic_count, 2);
        assert_eq!(
            app.world_mut().query::<&KaraokeLyricBar>().iter(app.world()).count(),
            0,
            "Invented KaraokeLyricBar pink box must be removed"
        );
    }

    #[test]
    fn game_tv_controllers_visible_when_idle_hidden_when_playing() {
        let mut app = crate::tests::minimal_3d_test_app(OfficeLayout::Pro);
        app.update();

        let pads = app
            .world_mut()
            .query::<&GameTv>()
            .single(app.world())
            .expect("Pro GameTv")
            .gamepad_ents;
        for p in pads {
            assert_eq!(
                *app.world().get::<Visibility>(p).unwrap(),
                Visibility::Inherited,
                "GameTv controllers must rest visible on unit when TV is idle"
            );
        }

        // Activating GameTv hides the tabletop controllers (players pick them up)
        app.world_mut().send_event(PropActivated {
            id: "game-tv",
            place: "lounge",
            label: "Console TV",
        });
        for _ in 0..4 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(80));
            app.update();
        }
        for p in pads {
            assert_eq!(
                *app.world().get::<Visibility>(p).unwrap(),
                Visibility::Hidden,
                "GameTv tabletop controllers must hide while players are gaming"
            );
        }
    }
}
