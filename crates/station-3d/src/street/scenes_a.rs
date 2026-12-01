//! UV-mapped 3D street landmark modules: Vietcombank ATM (`street-atm`), V-Green EV swap
//! cabinet + e-scooter row with 5-bar battery gauges (`street-ev`), Korean Photo Studio
//! (`street-photo`), and 20×44ft Pickleball court + doubles rally (`street-pickle`).

use crate::audio::{SfxEngine, SfxKind};
use crate::backdrops::{BackdropAssets, BackdropEntity};
use crate::cast::{CastClock, CastEvents};
use crate::life::OfficeLifeState;
use crate::palette::WorldEntity;
use crate::street::city_grid::{CityGridData, STREET_W};
use crate::street::scenes_b::{
    ScheduledVignette, StreetClockOverride, VignetteKind, VignetteSchedule, is_vn_lunar_1_or_15,
};
use crate::street::{GY, PAVE_Y, SpotFinder, StreetMeshBuilder, spawn_backdrop_uv_quad};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use chrono::{Datelike, NaiveDate, Timelike};
use station_canvas2d::street_surfaces::{
    draw_atm_atlas, draw_ev_cabinet_atlas, draw_photo_studio_atlas, draw_pickleball_atlas,
};
use station_canvas2d::{FontEngine, RgbaSurface};
use std::f32::consts::{FRAC_PI_2, PI};

/// Hanoi Ring Road 1 Low-Emission Zone (LEZ) signpost takes effect on `2026-07-01` (`street-ev.js`).
pub fn is_hanoi_lez_active(city: &str, date: NaiveDate) -> bool {
    let is_hn = city.eq_ignore_ascii_case("hn") || city.eq_ignore_ascii_case("hanoi");
    let Some(effective) = NaiveDate::from_ymd_opt(2026, 7, 1) else {
        return false;
    };
    is_hn && date >= effective
}

// USA Pickleball official court dimensions in metres (`street-pickle.js:30`)
const PB_W: f32 = 6.096;
const PB_L: f32 = 13.411;
const PB_K: f32 = 2.134;
const PB_LINE: f32 = 0.055;
const PB_TOP: f32 = 0.22;

#[derive(Component)]
pub struct StreetAtmBooth;

#[derive(Component)]
pub struct AtmPaydayQueue;

#[derive(Component)]
pub struct StreetEvStation;

#[derive(Component)]
pub struct EvLockerDoor {
    pub base_rot: Quat,
}

#[derive(Component)]
pub struct StreetHanoiLezSign;

#[derive(Component)]
pub struct StreetEvScooterRow {
    pub center: Vec3,
    pub half_extents: Vec2,
}

#[derive(Component)]
pub struct StreetPhotoStudio;

#[derive(Component)]
pub struct StreetPhotoFlash {
    pub phase: f32,
}

#[derive(Component)]
pub struct StreetPickleCourt;

#[derive(Component)]
pub struct StreetPickleFence;

#[derive(Component)]
pub struct PicklePlayerPaddle {
    pub base_rot: Quat,
    pub phase: f32,
}

#[derive(Component)]
pub struct PickleRallyBall {
    pub origin: Vec3,
    pub axis_x: bool,
    pub court_y: f32,
}

fn build_chain_link_surface() -> RgbaSurface {
    let w = 32_usize;
    let h = 32_usize;
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let dx = (x as i32 - 16).abs();
            let dy = (y as i32 - 16).abs();
            if (dx + dy - 16).abs() <= 1 {
                let i = (y * w + x) * 4;
                rgba[i] = 40;
                rgba[i + 1] = 52;
                rgba[i + 2] = 48;
                rgba[i + 3] = 228;
            }
        }
    }
    RgbaSurface {
        width: w as u32,
        height: h as u32,
        rgba,
    }
}

fn push_figure_with_headband(
    b: &mut StreetMeshBuilder,
    pos: Vec3,
    yaw: f32,
    shirt: &str,
    pants: &str,
    hair: &str,
    headband: Option<&str>,
) {
    push_figure(b, pos, yaw, shirt, pants, hair);
    if let Some(band_col) = headband {
        b.push_cyl(pos + Vec3::new(0.0, 1.50, 0.0), 0.12, 0.12, 0.03, 10, band_col);
        for side in [-0.07_f32, 0.07] {
            let rot = Quat::from_rotation_y(yaw);
            b.push_cyl_rot(pos + rot * Vec3::new(0.0, 1.56, side), 0.008, 0.03, 0.09, 6, rot, band_col);
        }
    }
}

fn push_figure(b: &mut StreetMeshBuilder, pos: Vec3, yaw: f32, shirt: &str, pants: &str, hair: &str) {
    let rot = Quat::from_rotation_y(yaw);
    b.push_box_rot(pos + rot * Vec3::new(0.0, 0.36, -0.09), Vec3::new(0.13, 0.72, 0.13), rot, pants);
    b.push_box_rot(pos + rot * Vec3::new(0.0, 0.36, 0.09), Vec3::new(0.13, 0.72, 0.13), rot, pants);
    b.push_box_rot(pos + rot * Vec3::new(0.0, 0.98, 0.0), Vec3::new(0.24, 0.54, 0.36), rot, shirt);
    b.push_sphere(pos + Vec3::new(0.0, 1.40, 0.0), Vec3::splat(0.125), "#E8C2A0");
    b.push_sphere(pos + Vec3::new(0.0, 1.45, 0.0), Vec3::new(0.13, 0.09, 0.13), hair);
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_street_scenes_a(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ba: &mut BackdropAssets,
    fonts: &mut FontEngine,
    grid: &CityGridData,
    finder: &mut SpotFinder,
    night: bool,
) {
    spawn_street_scenes_a_with_city(
        commands, meshes, materials, images, ba, fonts, grid, finder, night, "hn",
    );
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_street_scenes_a_with_city(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ba: &mut BackdropAssets,
    fonts: &mut FontEngine,
    grid: &CityGridData,
    finder: &mut SpotFinder,
    night: bool,
    city: &str,
) {
    spawn_street_scenes_a_with_city_and_date(
        commands,
        meshes,
        materials,
        images,
        ba,
        fonts,
        grid,
        finder,
        night,
        city,
        chrono::Local::now().date_naive(),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_street_scenes_a_with_city_and_date(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ba: &mut BackdropAssets,
    fonts: &mut FontEngine,
    grid: &CityGridData,
    finder: &mut SpotFinder,
    night: bool,
    city: &str,
    date: NaiveDate,
) {
    let mut solid = StreetMeshBuilder::default();
    let mut glass = StreetMeshBuilder::default();
    let mut atm_queue = StreetMeshBuilder::default();
    let mut pb_players = StreetMeshBuilder::default();

    // ==================== 1. VIETCOMBANK ATM BOOTH (`street-atm.js`) ====================
    if let Some(f) = finder
        .find(4.2, 1.3, 2.0, true, 42.0)
        .or_else(|| finder.find(4.2, 1.3, 2.0, true, 64.0))
    {
        let rot = f.face_out_rot();
        let bx = -1.25;
        let h0 = 0.06;
        let h = 2.50;
        let wd = 1.50;
        let dp = 1.30;

        // Concrete step, floor, back & side walls, light-green stripes, roof, green fascia box, AC unit
        solid.push_box_rot(f.at(bx, 0.0, 0.0), Vec3::new(wd + 0.2, 0.12, dp + 0.2), rot, "#A9AEB4");
        solid.push_box_rot(f.at(bx, 0.0, h0 + 0.02), Vec3::new(wd, 0.04, dp), rot, "#D6D9DC");
        solid.push_box_rot(f.at(bx, -dp * 0.5 + 0.03, h0 + (h - 0.42) * 0.5), Vec3::new(wd, h - 0.42, 0.06), rot, "#F2F4F3");
        for s in [-1.0_f32, 1.0] {
            solid.push_box_rot(f.at(bx + s * (wd * 0.5 - 0.03), 0.0, h0 + (h - 0.42) * 0.5), Vec3::new(0.06, h - 0.42, dp), rot, "#F2F4F3");
            solid.push_box_rot(f.at(bx + s * (wd * 0.5 - 0.03), dp * 0.5 - 0.20, h0 + 0.95), Vec3::new(0.07, 1.30, 0.10), rot, "#8DC63F");
            solid.push_box_rot(f.at(bx + s * (wd * 0.5 - 0.04), dp * 0.5 - 0.04, h0 + (h - 0.42) * 0.5), Vec3::new(0.08, h - 0.42, 0.08), rot, "#C9CED6");
        }
        solid.push_box_rot(f.at(bx, 0.0, h0 + h), Vec3::new(wd + 0.06, 0.06, dp + 0.06), rot, "#E3E6E9");
        solid.push_box_rot(f.at(bx, 0.0, h0 + h - 0.21), Vec3::new(wd + 0.06, 0.42, dp + 0.06), rot, "#00703C");
        solid.push_box_rot(f.at(bx + wd * 0.5 + 0.14, -0.25, h0 + 1.65), Vec3::new(0.36, 0.50, 0.22), rot, "#EEF0F2");
        // Glass front pane
        glass.push_box_rot(f.at(bx, dp * 0.5 - 0.02, h0 + (h - 0.42) * 0.5), Vec3::new(wd - 0.16, h - 0.46, 0.02), rot, "#DDF2E8");

        // Interior ATM machine + slanted keypad + receipt bin
        solid.push_box_rot(f.at(bx, -0.36, h0 + 0.71), Vec3::new(0.68, 1.42, 0.50), rot, "#5E6670");
        solid.push_box_rot(f.at(bx, -0.06, h0 + 0.98), Vec3::new(0.56, 0.04, 0.24), rot * Quat::from_rotation_x(0.32), "#3A3F47");
        solid.push_cyl(f.at(bx + 0.55, -0.40, h0 + 0.18), 0.11, 0.10, 0.36, 10, "#2B2F36");

        // Payday queue figures waiting along the sidewalk (shown on paydays)
        for (k, qx) in [0.15_f32, 0.95, 1.75].iter().enumerate() {
            let shirts = ["#2E6FB5", "#1F9E4A", "#B85C7A"];
            push_figure(&mut atm_queue, f.at(*qx, 0.85, -0.06), f.yaw, shirts[k], "#2B2F36", "#241E1A");
        }

        // UV-cropped Vietcombank 512×512 ATM atlas panels (ZERO uncropped sprite sheet!)
        let atm_mat = ba.textured(images, materials, draw_atm_atlas(fonts), night, 0.35);
        // Fascia front [0, 0, 512, 144] & back
        spawn_backdrop_uv_quad(
            commands, meshes, ba, atm_mat.clone(), 512.0, 512.0, [0.0, 0.0, 512.0, 144.0],
            f.at(bx, dp * 0.5 + 0.04, h0 + h - 0.21), Vec2::new(wd + 0.04, 0.40), rot,
        );
        spawn_backdrop_uv_quad(
            commands, meshes, ba, atm_mat.clone(), 512.0, 512.0, [0.0, 0.0, 512.0, 144.0],
            f.at(bx, -dp * 0.5 - 0.04, h0 + h - 0.21), Vec2::new(wd + 0.04, 0.40), rot * Quat::from_rotation_y(PI),
        );
        // Fascia sides [0, 144, 512, 144]
        for s in [-1.0_f32, 1.0] {
            spawn_backdrop_uv_quad(
                commands, meshes, ba, atm_mat.clone(), 512.0, 512.0, [0.0, 144.0, 512.0, 144.0],
                f.at(bx + s * (wd * 0.5 + 0.04), 0.0, h0 + h - 0.21), Vec2::new(dp + 0.04, 0.40),
                rot * Quat::from_rotation_y(s * FRAC_PI_2),
            );
        }
        // Frosted glass band [0, 288, 512, 64] & QR notice [192, 432, 320, 80]
        spawn_backdrop_uv_quad(
            commands, meshes, ba, atm_mat.clone(), 512.0, 512.0, [0.0, 288.0, 512.0, 64.0],
            f.at(bx, dp * 0.5 + 0.01, h0 + 1.15), Vec2::new(wd - 0.14, 0.22), rot,
        );
        spawn_backdrop_uv_quad(
            commands, meshes, ba, atm_mat.clone(), 512.0, 512.0, [192.0, 432.0, 320.0, 80.0],
            f.at(bx + 0.36, dp * 0.5 + 0.012, h0 + 1.56), Vec2::new(0.46, 0.14), rot,
        );
        // Interior machine screen [0, 352, 192, 144] & header [192, 352, 320, 80]
        spawn_backdrop_uv_quad(
            commands, meshes, ba, atm_mat.clone(), 512.0, 512.0, [0.0, 352.0, 192.0, 144.0],
            f.at(bx, -0.10, h0 + 1.24), Vec2::new(0.44, 0.34), rot,
        );
        spawn_backdrop_uv_quad(
            commands, meshes, ba, atm_mat, 512.0, 512.0, [192.0, 352.0, 320.0, 80.0],
            f.at(bx, -0.10, h0 + 1.52), Vec2::new(0.64, 0.18), rot,
        );
        commands.spawn((WorldEntity, BackdropEntity, StreetAtmBooth, Transform::from_translation(f.origin)));
    }

    // ==================== 2. V-GREEN EV SWAP CABINET + E-SCOOTER ROW (`street-ev.js`) ====================
    if let Some(f) = finder
        .find(3.2, 1.4, 1.9, true, 46.0)
        .or_else(|| finder.find(3.2, 1.4, 1.9, true, 66.0))
    {
        let rot = f.face_out_rot();
        let (cw, ch, cd) = (1.76, 2.08, 0.68);
        // White cabinet body + green canopy roof + concrete plinth + hinged battery locker door
        solid.push_box_rot(f.at(0.0, 0.0, 0.04), Vec3::new(cw + 0.24, 0.08, cd + 0.24), rot, "#A9AEB4");
        solid.push_box_rot(f.at(0.0, 0.0, 0.08 + ch * 0.5), Vec3::new(cw, ch, cd), rot, "#F4F6F5");
        solid.push_box_rot(f.at(0.0, 0.12, 0.08 + ch + 0.04), Vec3::new(cw + 0.22, 0.08, cd + 0.36), rot, "#00A651");
        let door_mesh = ba.add_mesh(meshes, Mesh::from(Cuboid::new(0.28, 0.22, 0.025)));
        let door_mat = ba.mat(materials, "#00A651", 0.35, 0.2);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            EvLockerDoor { base_rot: rot },
            Mesh3d(door_mesh),
            MeshMaterial3d(door_mat),
            Transform::from_translation(f.at(-0.36, cd * 0.5 + 0.02, 0.08 + 0.92)).with_rotation(rot),
        ));
        let spawn_lez = is_hanoi_lez_active(city, date);
        if spawn_lez {
            // Hanoi Ring Road 1 LEZ signpost beside cabinet (Hanoi only)
            solid.push_cyl(f.at(1.32, 0.25, 1.10), 0.03, 0.03, 2.20, 8, "#5E6670");
            solid.push_box_rot(f.at(1.32, 0.25, 1.88), Vec3::new(0.54, 0.68, 0.04), rot, "#1F5FB4");
        }

        // UV-cropped V-Green EV cabinet atlas (downsampled 2x for lean VRAM/RAM; UVs stay normalized)
        let ev_mat = ba.textured(
            images,
            materials,
            draw_ev_cabinet_atlas(fonts).downsample_half(),
            night,
            0.38,
        );
        spawn_backdrop_uv_quad(
            commands, meshes, ba, ev_mat.clone(), 1024.0, 640.0, [0.0, 0.0, 512.0, 640.0],
            f.at(0.0, cd * 0.5 + 0.012, 0.08 + ch * 0.5), Vec2::new(cw - 0.04, ch - 0.04), rot,
        );
        for s in [-1.0_f32, 1.0] {
            spawn_backdrop_uv_quad(
                commands, meshes, ba, ev_mat.clone(), 1024.0, 640.0, [512.0, 0.0, 256.0, 640.0],
                f.at(s * (cw * 0.5 + 0.012), 0.0, 0.08 + ch * 0.5), Vec2::new(cd - 0.02, ch - 0.04),
                rot * Quat::from_rotation_y(s * FRAC_PI_2),
            );
        }
        if spawn_lez {
            let lez_quad = spawn_backdrop_uv_quad(
                commands, meshes, ba, ev_mat, 1024.0, 640.0, [768.0, 0.0, 256.0, 320.0],
                f.at(1.32, 0.28, 1.88), Vec2::new(0.50, 0.64), rot,
            );
            commands.entity(lez_quad).insert(StreetHanoiLezSign);
        }

        // Row of 5 parked electric scooters on unobstructed sidewalk (far-side kerb in HQ to clear terrace)
        let ev_cols = ["#F2F4F7", "#22B8BE", "#3B7AD9", "#E85D4A", "#2B2F36"];
        let bar_cols = ["#3DDC84", "#3DDC84", "#F2B544", "#3DDC84", "#FF5F5F"];
        let row_z = if grid.layout.is_hq() {
            grid.sb.z1 + STREET_W + 1.05
        } else {
            grid.sb.z1 - 0.85
        };
        for (i, col) in ev_cols.iter().enumerate() {
            let bx = grid.office_mid.x - 4.0 + i as f32 * 0.92;
            let base = Vec3::new(bx, PAVE_Y, row_z);
            solid.push_box(base + Vec3::new(0.0, 0.52, 0.0), Vec3::new(0.36, 0.30, 1.30), col);
            solid.push_box(base + Vec3::new(0.0, 0.78, -0.44), Vec3::new(0.42, 0.46, 0.16), col);
            solid.push_box(base + Vec3::new(0.0, 0.72, 0.18), Vec3::new(0.32, 0.10, 0.68), "#1C1E22");
            solid.push_box(base + Vec3::new(0.0, 0.90, -0.53), Vec3::new(0.34, 0.05, 0.03), "#EAF6FF");
            // 5-bar battery gauge along the side body
            let bars_lit = if i == 4 { 1 } else if i == 2 { 3 } else { 5 };
            for b_idx in 0..5 {
                let c = if b_idx < bars_lit { bar_cols[i] } else { "#2A2F36" };
                solid.push_box(
                    base + Vec3::new(0.19, 0.56, -0.10 + b_idx as f32 * 0.08),
                    Vec3::new(0.02, 0.08, 0.05),
                    c,
                );
            }
        }
        let row_cx = grid.office_mid.x - 4.0 + 2.0 * 0.92;
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            StreetEvScooterRow {
                center: Vec3::new(row_cx, PAVE_Y, row_z),
                half_extents: Vec2::new(2.05, 0.65),
            },
            Transform::from_translation(Vec3::new(row_cx, PAVE_Y, row_z)),
        ));
        commands.spawn((WorldEntity, BackdropEntity, StreetEvStation, Transform::from_translation(f.origin)));
    }

    // ==================== 3. KOREAN SELF PHOTO STUDIO (`street-photo.js`) ====================
    if let Some(f) = finder
        .find(5.6, 2.7, 2.75, true, 48.0)
        .or_else(|| finder.find(5.6, 2.7, 2.75, true, 68.0))
    {
        let rot = f.face_out_rot();
        let (x0, x1, z0, z1, fl, h) = (-2.45_f32, 2.45_f32, -1.20_f32, 1.15_f32, 0.15_f32, 2.75_f32);
        let w = x1 - x0;
        let d = z1 - z0;
        // Pink corrugated shipping container + roof + floor + corner blocks
        solid.push_box_rot(f.at(0.0, 0.0, fl + 0.02), Vec3::new(w, 0.06, d), rot, "#F4EFF1");
        solid.push_box_rot(f.at(0.0, 0.0, h - 0.04), Vec3::new(w, 0.08, d), rot, "#E8A9BE");
        solid.push_box_rot(f.at(0.0, z0 + 0.03, (h + fl) * 0.5), Vec3::new(w, h - fl, 0.06), rot, "#F5B8CC");
        for sx in [x0 + 0.03, x1 - 0.03] {
            solid.push_box_rot(f.at(sx, 0.0, (h + fl) * 0.5), Vec3::new(0.06, h - fl, d), rot, "#F5B8CC");
        }
        // Container ribs on back
        let mut rx = x0 + 0.25;
        while rx < x1 - 0.15 {
            solid.push_box_rot(f.at(rx, z0 - 0.015, (h + fl) * 0.5), Vec3::new(0.10, h - fl - 0.2, 0.03), rot, "#E9A3BB");
            rx += 0.42;
        }
        // Dark neon sign backing + front mullions + step
        solid.push_box_rot(f.at(0.0, z1 - 0.03, h - 0.33), Vec3::new(w, 0.52, 0.08), rot, "#2A1420");
        for mx in [x0 + 0.05, -0.85, 0.45, 1.25, x1 - 0.05] {
            solid.push_box_rot(f.at(mx, z1 - 0.03, fl + 1.02), Vec3::new(0.06, 2.02, 0.07), rot, "#F4F4F2");
        }
        glass.push_box_rot(f.at(-0.6, z1 - 0.02, fl + 1.02), Vec3::new(3.5, 2.0, 0.02), rot, "#FFEAF2");

        // Two interior photo booths behind pink & black pleated curtains + ring lights
        let flash_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.14)));
        let flash_mat = ba.mat_emissive(materials, "#FFF6FB", 3.4);
        for (idx, (bx0, bx1, curt_col)) in [(-2.30_f32, -0.95_f32, "#F28AB2"), (-0.85, 0.35, "#2B2F36")].iter().enumerate() {
            let bcx = (bx0 + bx1) * 0.5;
            let bw = bx1 - bx0;
            solid.push_box_rot(f.at(*bx0, -0.52, fl + 1.10), Vec3::new(0.05, 2.15, 1.32), rot, "#2B2F36");
            solid.push_box_rot(f.at(*bx1, -0.52, fl + 1.10), Vec3::new(0.05, 2.15, 1.32), rot, "#2B2F36");
            // Curtain hanging with 0.7m gap underneath so feet show
            solid.push_box_rot(f.at(bcx, 0.16, fl + 1.44), Vec3::new(bw - 0.06, 1.38, 0.04), rot, curt_col);
            // Camera console + ring light inside
            solid.push_box_rot(f.at(bcx, z0 + 0.14, fl + 1.50), Vec3::new(0.46, 0.38, 0.08), rot, "#1E2125");
            // Animated flash bulb inside booth (shared mesh & emissive material across both booths)
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                StreetPhotoFlash { phase: idx as f32 * 2.7 },
                Mesh3d(flash_mesh.clone()),
                MeshMaterial3d(flash_mat.clone()),
                Transform::from_translation(f.at(bcx, z0 + 0.24, fl + 1.72)),
                Visibility::Hidden,
            ));
        }
        // Props table with 4 legs + headband basket + full-length mirror + sidewalk A-frame board
        solid.push_box_rot(f.at(1.25, -0.75, fl + 0.78), Vec3::new(0.70, 0.05, 0.45), rot, "#F4F4F2");
        for lx in [-0.30_f32, 0.30] {
            for lz in [-0.18_f32, 0.18] {
                solid.push_box_rot(f.at(1.25 + lx, -0.75 + lz, fl + 0.39), Vec3::new(0.03, 0.78, 0.03), rot, "#C9CED6");
            }
        }
        solid.push_cyl(f.at(1.25, -0.75, fl + 0.88), 0.20, 0.16, 0.16, 10, "#C9A86A");
        solid.push_cyl(f.at(1.18, -0.75, fl + 0.98), 0.07, 0.07, 0.025, 10, "#FF8FB8");
        solid.push_cyl(f.at(1.33, -0.72, fl + 0.98), 0.07, 0.07, 0.025, 10, "#FFD84A");
        solid.push_box_rot(f.at(x1 - 0.07, -0.55, fl + 1.25), Vec3::new(0.04, 1.40, 0.70), rot, "#DCEAF2");
        solid.push_box_rot(f.at(2.15, 1.55, 0.56), Vec3::new(0.76, 1.06, 0.06), rot * Quat::from_rotation_x(-0.15), "#E8327A");

        // Populated studio visitors: 2 posing in booths behind curtains (headbands on) + 2 friends at prop rack/entrance
        push_figure_with_headband(&mut solid, f.at(-1.62, -0.45, fl), f.yaw - FRAC_PI_2, "#FFB5C8", "#F4F4F2", "#1E1A18", Some("#FF8FB8"));
        push_figure_with_headband(&mut solid, f.at(-0.25, -0.45, fl), f.yaw - FRAC_PI_2, "#B8E3F2", "#2B2F36", "#2B2420", Some("#FFD84A"));
        push_figure_with_headband(&mut solid, f.at(1.28, -0.18, fl), f.yaw + 2.4, "#F4F4F2", "#2B3A55", "#3A2A20", Some("#FF8FB8"));
        push_figure_with_headband(&mut solid, f.at(1.75, 0.55, fl), f.yaw - 0.5, "#C9B8FF", "#2B2F36", "#5A3A2A", None);

        // UV-cropped Korean Photo Studio atlas (downsampled 2x for lean VRAM/RAM; UVs stay normalized)
        let photo_mat = ba.textured(
            images,
            materials,
            draw_photo_studio_atlas(fonts).downsample_half(),
            true,
            0.35,
        );
        // Neon sign [0, 0, 1024, 192]
        spawn_backdrop_uv_quad(
            commands, meshes, ba, photo_mat.clone(), 1024.0, 512.0, [0.0, 0.0, 1024.0, 192.0],
            f.at(0.0, z1 + 0.02, h - 0.33), Vec2::new(w - 0.06, 0.50), rot,
        );
        // Price board A-frame [0, 192, 384, 320]
        spawn_backdrop_uv_quad(
            commands, meshes, ba, photo_mat.clone(), 1024.0, 512.0, [0.0, 192.0, 384.0, 320.0],
            f.at(2.15, 1.59, 0.56), Vec2::new(0.72, 1.00), rot * Quat::from_rotation_x(-0.15),
        );
        // Sample photo strips wall [384, 192, 400, 200]
        spawn_backdrop_uv_quad(
            commands, meshes, ba, photo_mat.clone(), 1024.0, 512.0, [384.0, 192.0, 400.0, 200.0],
            f.at(1.30, z0 + 0.08, fl + 1.52), Vec2::new(1.35, 0.68), rot,
        );
        // Booth countdown screens [784, 192, 240, 160]
        for bcx in [-1.62_f32, -0.25] {
            spawn_backdrop_uv_quad(
                commands, meshes, ba, photo_mat.clone(), 1024.0, 512.0, [784.0, 192.0, 240.0, 160.0],
                f.at(bcx, z0 + 0.19, fl + 1.50), Vec2::new(0.42, 0.30), rot,
            );
        }
        commands.spawn((WorldEntity, BackdropEntity, StreetPhotoStudio, Transform::from_translation(f.origin)));
    }

    // ==================== 4. 20×44FT PICKLEBALL COURT + DOUBLES RALLY (`street-pickle.js`) ====================
    if let Some(site) = grid.pickle {
        let cx = (site.x0 + site.x1) * 0.5;
        let cz = (site.z0 + site.z1) * 0.5;
        let lf = if site.axis_x { site.x1 - site.x0 } else { site.z1 - site.z0 };
        let wf = if site.axis_x { site.z1 - site.z0 } else { site.x1 - site.x0 };
        let court_rot = if site.axis_x { Quat::IDENTITY } else { Quat::from_rotation_y(FRAC_PI_2) };
        let pt = |lx: f32, ly: f32, lz: f32| Vec3::new(cx, GY, cz) + court_rot * Vec3::new(lx, ly, lz);

        // Concrete slab + green surround + 20×44ft blue acrylic court + crisp 5.5cm white markings
        solid.push_box_rot(pt(0.0, PB_TOP * 0.5, 0.0), Vec3::new(lf, PB_TOP, wf), court_rot, "#A3A7A6");
        solid.push_box_rot(pt(0.0, PB_TOP + 0.008, 0.0), Vec3::new(lf - 0.12, 0.016, wf - 0.12), court_rot, "#2F7356");
        let cl = PB_L.min(lf - 0.8);
        let cw = PB_W.min(wf - 0.8);
        let hl = cl * 0.5;
        let hw = cw * 0.5;
        let kl = PB_K.min(hl * 0.45);
        solid.push_box_rot(pt(0.0, PB_TOP + 0.018, 0.0), Vec3::new(cl, 0.012, cw), court_rot, "#2C5C9C");

        let ly = PB_TOP + 0.027;
        for s in [-1.0_f32, 1.0] {
            // Baselines, sidelines, non-volley kitchen lines, center service lines
            solid.push_box_rot(pt(s * (hl - PB_LINE * 0.5), ly, 0.0), Vec3::new(PB_LINE, 0.006, cw), court_rot, "#F4F6F2");
            solid.push_box_rot(pt(0.0, ly, s * (hw - PB_LINE * 0.5)), Vec3::new(cl, 0.006, PB_LINE), court_rot, "#F4F6F2");
            solid.push_box_rot(pt(s * kl, ly, 0.0), Vec3::new(PB_LINE, 0.006, cw), court_rot, "#F4F6F2");
            let svc_len = (hl - kl).max(0.5);
            solid.push_box_rot(pt(s * (kl + svc_len * 0.5), ly, 0.0), Vec3::new(svc_len, 0.006, PB_LINE), court_rot, "#F4F6F2");
        }
        // Net posts + top tape + net body
        for s in [-1.0_f32, 1.0] {
            solid.push_cyl(pt(0.0, PB_TOP + 0.46, s * (hw + 0.25)), 0.035, 0.035, 0.92, 8, "#1E2125");
        }
        solid.push_box_rot(pt(0.0, PB_TOP + 0.88, 0.0), Vec3::new(0.04, 0.06, cw + 0.44), court_rot, "#F6F8FA");
        glass.push_box_rot(pt(0.0, PB_TOP + 0.48, 0.0), Vec3::new(0.02, 0.74, cw + 0.40), court_rot, "#2A3038");

        // 3.0 m chain-link perimeter fence + open entrance gate + 4 corner LED floodlight poles + 2 legged benches
        let hf = lf * 0.5 - 0.08;
        let hwf = wf * 0.5 - 0.08;
        let fh = 3.0_f32;
        let gate0 = hf - 2.6;
        let gate1 = hf - 1.4;
        let fence_post_hex = "#24463A";

        // Corner LED floodlight poles
        for sx in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                solid.push_cyl(pt(sx * hf, PB_TOP + 2.1, sz * hwf), 0.045, 0.055, 4.2, 8, fence_post_hex);
                solid.push_box_rot(pt(sx * (hf - 0.18), PB_TOP + 4.18, sz * (hwf - 0.18)), Vec3::new(0.42, 0.16, 0.22), court_rot, "#EEF6FF");
            }
        }
        // Perimeter intermediate fence posts every ~2.5 m along sidelines & ends + gate frame posts
        let n_posts_x = ((lf / 2.5).round() as usize).max(2);
        for i in 0..=n_posts_x {
            let fx = -hf + (i as f32 / n_posts_x as f32) * (hf * 2.0);
            solid.push_cyl(pt(fx, PB_TOP + fh * 0.5, -hwf), 0.032, 0.035, fh, 6, fence_post_hex);
            if !(fx > gate0 + 0.08 && fx < gate1 - 0.08) {
                solid.push_cyl(pt(fx, PB_TOP + fh * 0.5, hwf), 0.032, 0.035, fh, 6, fence_post_hex);
            }
        }
        let n_posts_z = ((wf / 2.5).round() as usize).max(2);
        for j in 1..n_posts_z {
            let fz = -hwf + (j as f32 / n_posts_z as f32) * (hwf * 2.0);
            for sx in [-hf, hf] {
                solid.push_cyl(pt(sx, PB_TOP + fh * 0.5, fz), 0.032, 0.035, fh, 6, fence_post_hex);
            }
        }
        // Gate posts + transom + swung-open gate leaf on +hwf kerb side
        for gx in [gate0, gate1] {
            solid.push_cyl(pt(gx, PB_TOP + fh * 0.5, hwf), 0.04, 0.04, fh, 6, fence_post_hex);
        }
        solid.push_box_rot(pt((gate0 + gate1) * 0.5, PB_TOP + 2.1, hwf), Vec3::new(gate1 - gate0, 0.05, 0.05), court_rot, fence_post_hex);
        solid.push_box_rot(pt(gate1 - 0.03, PB_TOP + 1.05, hwf + 0.55), Vec3::new(0.04, 1.95, 1.10), court_rot, fence_post_hex);
        // Perimeter bottom & top rails
        for ry in [PB_TOP + 0.08, PB_TOP + fh - 0.02] {
            solid.push_box_rot(pt(0.0, ry, -hwf), Vec3::new(hf * 2.0, 0.04, 0.04), court_rot, fence_post_hex);
            solid.push_box_rot(pt(-hf, ry, 0.0), Vec3::new(0.04, 0.04, hwf * 2.0), court_rot, fence_post_hex);
            solid.push_box_rot(pt(hf, ry, 0.0), Vec3::new(0.04, 0.04, hwf * 2.0), court_rot, fence_post_hex);
            let seg_l_len = (gate0 - (-hf)).max(0.2);
            let seg_r_len = (hf - gate1).max(0.2);
            solid.push_box_rot(pt(-hf + seg_l_len * 0.5, ry, hwf), Vec3::new(seg_l_len, 0.04, 0.04), court_rot, fence_post_hex);
            solid.push_box_rot(pt(gate1 + seg_r_len * 0.5, ry, hwf), Vec3::new(seg_r_len, 0.04, 0.04), court_rot, fence_post_hex);
        }

        // Diamond chain-link mesh panels around all 4 perimeter sides + upper gate/windscreen gap
        let mut link_builder = StreetMeshBuilder::default();
        let push_link_panel = |lb: &mut StreetMeshBuilder, a_pt: Vec3, b_pt: Vec3, y0: f32, h: f32, nrm_local: Vec3| {
            let p0 = pt(a_pt.x, y0, a_pt.z);
            let p1 = pt(b_pt.x, y0, b_pt.z);
            let p2 = pt(b_pt.x, y0 + h, b_pt.z);
            let p3 = pt(a_pt.x, y0 + h, a_pt.z);
            let w_span = (b_pt - a_pt).length().max(0.2);
            let u_rep = w_span * 8.0;
            let v_rep = h * 8.0;
            lb.push_quad(
                p0,
                p1,
                p2,
                p3,
                court_rot * nrm_local,
                [[0.0, 0.0], [u_rep, 0.0], [u_rep, v_rep], [0.0, v_rep]],
                [1.0, 1.0, 1.0, 1.0],
            );
        };
        // Back sideline (-hwf) & front sideline (+hwf left/right of gate + above gate)
        push_link_panel(&mut link_builder, Vec3::new(-hf, 0.0, -hwf), Vec3::new(hf, 0.0, -hwf), PB_TOP, fh, Vec3::Z);
        push_link_panel(&mut link_builder, Vec3::new(-hf, 0.0, hwf), Vec3::new(gate0, 0.0, hwf), PB_TOP, fh, Vec3::Z);
        push_link_panel(&mut link_builder, Vec3::new(gate1, 0.0, hwf), Vec3::new(hf, 0.0, hwf), PB_TOP, fh, Vec3::Z);
        push_link_panel(&mut link_builder, Vec3::new(gate0, 0.0, hwf), Vec3::new(gate1, 0.0, hwf), PB_TOP + 2.10, fh - 2.10, Vec3::Z);
        // End panels above the 1.25 m windscreens
        push_link_panel(&mut link_builder, Vec3::new(-hf, 0.0, -hwf), Vec3::new(-hf, 0.0, hwf), PB_TOP + 1.98, fh - 1.98, Vec3::X);
        push_link_panel(&mut link_builder, Vec3::new(hf, 0.0, -hwf), Vec3::new(hf, 0.0, hwf), PB_TOP + 1.98, fh - 1.98, Vec3::NEG_X);
        let link_img = ba.upload_repeating_image(images, build_chain_link_surface());
        let link_mat = ba.add_material(
            materials,
            StandardMaterial {
                base_color_texture: Some(link_img),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                perceptual_roughness: 0.7,
                ..default()
            },
        );
        if let Some(fence_ent) = link_builder.spawn(commands, meshes, ba, link_mat) {
            commands.entity(fence_ent).insert(StreetPickleFence);
        }

        for bx in [-2.6_f32, 2.6] {
            solid.push_box_rot(pt(bx, PB_TOP + 0.42, hwf - 0.42), Vec3::new(1.5, 0.06, 0.36), court_rot, "#3B6B8A");
            for leg_dx in [-0.65_f32, 0.65] {
                for leg_dz in [-0.14_f32, 0.14] {
                    solid.push_box_rot(pt(bx + leg_dx, PB_TOP + 0.21, hwf - 0.42 + leg_dz), Vec3::new(0.04, 0.42, 0.04), court_rot, "#3A3F47");
                }
            }
        }

        // 4 doubles players on court (2 per side, visors + animated swinging paddles!)
        let players = [
            (-kl - 1.3, -1.25, 0.0_f32, "#F2C230", "#2B2F36"),
            (-kl - 0.3, 1.25, 0.0, "#FF6B9A", "#F4F4F2"),
            (kl + 1.3, 1.25, PI, "#3F7CC4", "#2B2F36"),
            (kl + 0.3, -1.25, PI, "#3DDC84", "#F4F4F2"),
        ];
        let mut paddle_builder = StreetMeshBuilder::default();
        paddle_builder.push_cyl(Vec3::new(0.0, 0.11, 0.0), 0.015, 0.015, 0.22, 6, "#1E2125");
        paddle_builder.push_box(Vec3::new(0.0, 0.31, 0.0), Vec3::new(0.02, 0.24, 0.19), "#F2C230");
        let paddle_mesh = ba.add_mesh(meshes, paddle_builder.build());
        let paddle_mat = ba.mat(materials, "#FFFFFF", 0.45, 0.1);
        for (idx, (px, pz, pyaw, sh, pa)) in players.iter().enumerate() {
            let py = if site.axis_x { *pyaw } else { *pyaw + FRAC_PI_2 };
            push_figure(&mut pb_players, pt(*px, PB_TOP + 0.02, *pz), py, sh, pa, "#241E1A");
            let base_rot = Quat::from_rotation_y(py) * Quat::from_rotation_x(0.4);
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                ScheduledVignette { kind: VignetteKind::Pickleball },
                PicklePlayerPaddle {
                    base_rot,
                    phase: idx as f32 * 1.57,
                },
                Mesh3d(paddle_mesh.clone()),
                MeshMaterial3d(paddle_mat.clone()),
                Transform::from_translation(pt(*px, PB_TOP + 0.92, *pz + 0.22)).with_rotation(base_rot),
            ));
        }

        // UV-cropped Pickleball windscreen banners [0,0,1024,128] & gate board [0,128,512,384]
        let pb_mat = ba.textured(
            images,
            materials,
            draw_pickleball_atlas(fonts).downsample_half(),
            false,
            0.55,
        );
        for s in [-1.0_f32, 1.0] {
            spawn_backdrop_uv_quad(
                commands, meshes, ba, pb_mat.clone(), 1024.0, 512.0, [0.0, 0.0, 1024.0, 128.0],
                pt(s * (hf - 0.02), PB_TOP + 1.35, 0.0), Vec2::new(wf - 0.4, 1.25),
                court_rot * Quat::from_rotation_y(if s > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 }),
            );
        }
        spawn_backdrop_uv_quad(
            commands, meshes, ba, pb_mat, 1024.0, 512.0, [0.0, 128.0, 512.0, 384.0],
            pt(-hf + 1.4, PB_TOP + 1.25, hwf + 0.03), Vec2::new(1.55, 1.15), court_rot,
        );

        // Animated yellow-green rallying pickleball
        let ball_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.065)));
        let ball_mat = ba.mat_emissive(materials, "#D9EA4E", 1.1);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            ScheduledVignette { kind: VignetteKind::Pickleball },
            PickleRallyBall {
                origin: Vec3::new(cx, GY, cz),
                axis_x: site.axis_x,
                court_y: GY + PB_TOP + 0.95,
            },
            Mesh3d(ball_mesh),
            MeshMaterial3d(ball_mat),
            Transform::from_translation(pt(0.0, PB_TOP + 1.35, 0.0)),
        ));
        commands.spawn((WorldEntity, BackdropEntity, StreetPickleCourt, Transform::from_translation(Vec3::new(cx, GY, cz))));
    }

    let solid_mat = ba.mat(materials, "#FFFFFF", 0.62, 0.12);
    solid.spawn(commands, meshes, ba, solid_mat.clone());
    if let Some(ent) = atm_queue.spawn(commands, meshes, ba, solid_mat.clone()) {
        commands.entity(ent).insert(AtmPaydayQueue);
    }
    if let Some(ent) = pb_players.spawn(commands, meshes, ba, solid_mat) {
        commands.entity(ent).insert(ScheduledVignette { kind: VignetteKind::Pickleball });
    }
    let glass_mat = ba.mat_blend(materials, "#D6ECF7", 0.28, 0.12, false);
    glass.spawn(commands, meshes, ba, glass_mat);
}

#[allow(clippy::type_complexity)]
#[derive(SystemParam)]
pub struct ScenesAAnimParams<'w, 's> {
    clock_override: Option<Res<'w, StreetClockOverride>>,
    life: Option<Res<'w, OfficeLifeState>>,
    cast_clock: Option<Res<'w, CastClock>>,
    cast_events: Option<Res<'w, CastEvents>>,
    sfx: Option<ResMut<'w, SfxEngine>>,
    tf_set: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, (&'static PickleRallyBall, &'static mut Transform)>,
            Query<'w, 's, (&'static PicklePlayerPaddle, &'static mut Transform)>,
            Query<'w, 's, (&'static EvLockerDoor, &'static mut Transform)>,
        ),
    >,
    vis_set: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, (&'static StreetPhotoFlash, &'static mut Visibility)>,
            Query<'w, 's, &'static mut Visibility, With<AtmPaydayQueue>>,
        ),
    >,
}

/// Zero-allocation animation for Pickleball doubles rally arc, player paddles, Korean Photo Studio
/// booth flash, ATM payday queue, and V-Green EV locker door (all gated by schedule & rain).
pub fn animate_street_scenes_a_system(
    time: Res<Time>,
    mut p: ScenesAAnimParams,
    mut prev_pock_sign: Local<i8>,
    mut prev_flash_on: Local<bool>,
    mut last_atm_bucket: Local<u32>,
) {
    let t = time.elapsed_secs();
    let (hour, weekday, is_lunar) = if let Some(ov) = p.clock_override.as_deref() {
        (ov.hour, ov.weekday, ov.is_lunar_1_or_15)
    } else {
        let now = chrono::Local::now();
        (
            now.hour() as f32 + now.minute() as f32 / 60.0,
            now.weekday(),
            is_vn_lunar_1_or_15(now.date_naive()),
        )
    };
    let raining = p.life.as_deref().is_some_and(|l| l.rain_intensity > 0.05);
    let ci_green = p.cast_events.as_deref().is_some_and(|e| e.ci_green);
    let pickle_active = VignetteSchedule::is_active_with_weather(
        VignetteKind::Pickleball,
        hour,
        weekday,
        is_lunar,
        "hn",
        raining,
    ) || (ci_green && !raining);
    let photo_open = VignetteSchedule::is_active_with_weather(
        VignetteKind::PhotoStudio,
        hour,
        weekday,
        is_lunar,
        "hn",
        raining,
    );
    let is_payday = p.cast_clock.as_deref().is_some_and(CastClock::is_payday);
    let low_battery = p
        .cast_events
        .as_deref()
        .is_some_and(|e| e.battery_present && e.battery_pct < 20);

    let mut play_pock = false;
    if pickle_active && !p.tf_set.p0().is_empty() {
        let u = (t * 0.95).sin();
        let sign = if u >= 0.0 { 1 } else { -1 };
        if *prev_pock_sign != 0 && sign != *prev_pock_sign {
            play_pock = true;
        }
        *prev_pock_sign = sign;
        for (b, mut tf) in &mut p.tf_set.p0() {
            let along = u * 4.4;
            let across = (t * 0.48).cos() * 1.35;
            let arc_y = (1.0 - u * u) * 1.15;
            let offset = if b.axis_x {
                Vec3::new(along, 0.0, across)
            } else {
                Vec3::new(across, 0.0, -along)
            };
            tf.translation = Vec3::new(b.origin.x + offset.x, b.court_y + arc_y, b.origin.z + offset.z);
        }
        for (pad, mut tf) in &mut p.tf_set.p1() {
            let swing = (t * 2.8 + pad.phase).sin().max(0.0).powi(2) * 0.85;
            tf.rotation = pad.base_rot * Quat::from_rotation_z(-swing);
        }
    }
    // Hinged EV battery swap locker door opens during low-battery swap cycles
    let door_angle = if low_battery {
        ((t * 0.8).sin() * 0.5 + 0.5) * 1.15
    } else {
        0.0
    };
    for (door, mut tf) in &mut p.tf_set.p2() {
        tf.rotation = door.base_rot * Quat::from_rotation_y(-door_angle);
    }

    let mut any_flash_on = false;
    for (f, mut vis) in &mut p.vis_set.p0() {
        let cyc = (t + f.phase).rem_euclid(5.2);
        let on = photo_open && cyc < 0.14;
        if on {
            any_flash_on = true;
        }
        *vis = if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let play_shutter = any_flash_on && !*prev_flash_on;
    *prev_flash_on = any_flash_on;

    for mut vis in &mut p.vis_set.p1() {
        *vis = if is_payday && !raining {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let atm_present = !p.vis_set.p1().is_empty();
    let atm_bucket = (t / 12.0).floor() as u32;
    let play_beep = atm_present && is_payday && !raining && atm_bucket != *last_atm_bucket;
    if play_beep {
        *last_atm_bucket = atm_bucket;
    }

    if let Some(sfx) = p.sfx.as_deref_mut() {
        if play_pock {
            sfx.play_sfx(SfxKind::Pock);
        }
        if play_shutter {
            sfx.play_sfx(SfxKind::Shutter);
        }
        if play_beep {
            sfx.play_sfx(SfxKind::Beep);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrops::BackdropEntity;
    use crate::layout::{LayoutSpec, OfficeLayout};
    use crate::street::city_grid::spawn_city_grid;
    use bevy::render::mesh::VertexAttributeValues;
    use std::path::PathBuf;

    #[test]
    fn scenes_a_spawns_uv_cropped_atm_ev_photo_pickle_and_purges_zero_leaks() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(BackdropAssets::default());

        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
                        let mut cmds = world.commands();
                        let grid = spawn_city_grid(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &spec, false);
                        let mut finder = SpotFinder::new(grid.office_mid, grid.parks.clone(), grid.plazas.clone(), grid.trees.clone());
                        spawn_street_scenes_a(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &mut fonts, &grid, &mut finder, false);
                    });
                });
            });
        });
        world.flush();

        assert_eq!(world.query::<&StreetAtmBooth>().iter(&world).count(), 1);
        assert_eq!(world.query::<&StreetEvStation>().iter(&world).count(), 1);
        assert_eq!(world.query::<&StreetPhotoStudio>().iter(&world).count(), 1);
        assert_eq!(world.query::<&StreetPickleCourt>().iter(&world).count(), 1);
        assert_eq!(world.query::<&PickleRallyBall>().iter(&world).count(), 1);

        let meshes = world.resource::<Assets<Mesh>>();
        let cropped_quads = world
            .resource::<BackdropAssets>()
            .owned_meshes
            .iter()
            .filter_map(|h| meshes.get(h))
            .filter(|m| {
                if m.count_vertices() != 4 {
                    return false;
                }
                if let Some(VertexAttributeValues::Float32x2(uvs)) = m.attribute(Mesh::ATTRIBUTE_UV_0) {
                    let max_u = uvs.iter().map(|u| u[0]).fold(0.0_f32, f32::max);
                    let max_v = uvs.iter().map(|u| u[1]).fold(0.0_f32, f32::max);
                    let min_u = uvs.iter().map(|u| u[0]).fold(1.0_f32, f32::min);
                    let min_v = uvs.iter().map(|u| u[1]).fold(1.0_f32, f32::min);
                    (max_u - min_u) < 0.99 || (max_v - min_v) < 0.99
                } else {
                    false
                }
            })
            .count();
        assert!(cropped_quads >= 10, "expected >= 10 UV-cropped atlas quads, got {cropped_quads}");

        let ents: Vec<Entity> = world.query_filtered::<Entity, With<BackdropEntity>>().iter(&world).collect();
        for e in ents {
            world.despawn(e);
        }
        world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                    let mut imgs = world.resource_mut::<Assets<Image>>();
                    ba.purge(&mut meshes, &mut mats, &mut imgs);
                });
            });
        });
        assert_eq!(world.resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 0);
        assert_eq!(world.resource::<Assets<Image>>().len(), 0);
    }

    #[test]
    fn ev_lez_sign_requires_hanoi_and_2026_07_01() {
        let before = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        let on_day = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        let after = NaiveDate::from_ymd_opt(2026, 11, 28).unwrap();

        assert!(!is_hanoi_lez_active("hn", before));
        assert!(is_hanoi_lez_active("hn", on_day));
        assert!(is_hanoi_lez_active("hanoi", after));
        assert!(!is_hanoi_lez_active("hcm", on_day));
        assert!(!is_hanoi_lez_active("dn", after));

        // Verify 3D spawn gate respects exact date boundary
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        for (city, date, expected) in [("hn", before, 0usize), ("hn", on_day, 1), ("hcm", on_day, 0)] {
            let mut world = World::new();
            world.insert_resource(Assets::<Mesh>::default());
            world.insert_resource(Assets::<StandardMaterial>::default());
            world.insert_resource(Assets::<Image>::default());
            world.insert_resource(BackdropAssets::default());
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                        world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
                            let mut cmds = world.commands();
                            let grid = spawn_city_grid(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &spec, false);
                            let mut finder = SpotFinder::new(grid.office_mid, grid.parks.clone(), grid.plazas.clone(), grid.trees.clone());
                            spawn_street_scenes_a_with_city_and_date(
                                &mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &mut fonts, &grid, &mut finder, false, city, date,
                            );
                        });
                    });
                });
            });
            world.flush();
            assert_eq!(
                world.query::<&StreetHanoiLezSign>().iter(&world).count(),
                expected,
                "LEZ sign count mismatch for city={city} date={date}"
            );
        }
    }
}
