//! 1:1 Street traffic engine: decodes all 11 Kenney Car Kit models + wheel from `cars.json`,
//! adds procedural VinFast VF3, Xanh SM, city buses, Grab/Xanh SM scooters + SVG decals, sunny
//! `"ninja Lead"` floral sun-suits, 6 bulky loads (7-high foam & kumquat pots), 115/114 sirens
//! with lateral yielding, night beams, ≥33°C shade-stopping, 64 signal-obeying articulated
//! pedestrians, and all 4 sidewalk vendor setups (`street-life.js`, `street-riders.js`,
//! `street-shade.js`, `street-siren.js`, `street-folk.js`).

use crate::audio::{SfxEngine, SfxKind};
use crate::backdrops::{BackdropAssets, BackdropEntity};
use crate::camera::FirstPersonController;
use crate::life::OfficeLifeState;
use crate::lights::LightingState;
use crate::palette::WorldEntity;
use crate::quality::EffectiveQuality;
use crate::street::city_grid::{CityGridData, STREET_W, signal_color_of, signal_phase};
use crate::street::scenes_b::StreetClockOverride;
use crate::street::{CityRng, GY, PAVE_Y, StreetMeshBuilder, spawn_backdrop_uv_quad};
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use serde::Deserialize;
use station_canvas2d::canvas::{Canvas2d, RgbaSurface};
use station_canvas2d::street_surfaces::SignalColor;
use station_canvas2d::BrandRegistry;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

const CARS_JSON: &str = include_str!("../../../../assets/vehicles/cars.json");

pub const VEHICLE_SPECS_COUNT: usize = 15;

#[derive(Resource, Debug, Default, Clone)]
pub struct StreetTrafficState {
    pub walker_pos: Option<Vec2>,
}

impl StreetTrafficState {
    pub fn set_walker(&mut self, pos: Option<Vec2>) {
        self.walker_pos = pos;
    }
}

/// Returns `true` when a street vehicle heading along `dir_xz` should yield to a crosswalk walker.
pub fn should_yield_to_walker(veh_xz: Vec2, dir_xz: Vec2, walker: Option<Vec2>) -> bool {
    let Some(w) = walker else {
        return false;
    };
    let dir = dir_xz.normalize_or_zero();
    if dir.length_squared() < 1e-4 {
        return false;
    }
    let rel = w - veh_xz;
    let ahead = rel.dot(dir);
    let lateral = (rel - dir * ahead).length();
    (0.0..=10.0).contains(&ahead) && lateral < 1.6
}

/// Safe cruising speed clamped to bumper-to-bumper lead distance and red-signal stop distance.
pub fn compute_safe_vehicle_speed(
    desired: f32,
    dist_to_lead: Option<f32>,
    red_stop_dist: Option<f32>,
) -> f32 {
    let desired = desired.max(0.0);
    let mut gap = f32::INFINITY;
    if let Some(d) = dist_to_lead {
        gap = gap.min(d);
    }
    if let Some(r) = red_stop_dist {
        if (0.0..=2.2).contains(&r) {
            return 0.0;
        }
        if r > 2.2 {
            gap = gap.min(r);
        }
    }
    if gap <= 1.8 {
        0.0
    } else if gap < 6.5 {
        desired * ((gap - 1.8) / (6.5 - 1.8)).clamp(0.0, 1.0)
    } else {
        desired
    }
}

/// Exact `street-shade.js:61-65` predicate: scooters only wait back in tree/building shade
/// during dry sunny hot daytime hours (`09:00..=16:30`, `>= 33°C`, never at night or in rain).
pub fn should_seek_sun_shade(is_night: bool, rain: f32, temp_c: f32, hour: f32) -> bool {
    let h = hour.rem_euclid(24.0);
    !is_night && rain < 0.05 && temp_c >= 33.0 && (9.0..=16.5).contains(&h)
}

/// Diurnal traffic density multiplier (`street-life.js::busyAt`): rush-hour peaks at 08:00 & 18:00, quiet at 03:00.
pub fn busy_at(hour: f32) -> f32 {
    let h = hour.rem_euclid(24.0);
    if h < 5.0 {
        0.14
    } else if h < 7.0 {
        0.14 + (h - 5.0) / 2.0 * 0.66
    } else if h < 9.0 {
        0.95
    } else if h < 11.5 {
        0.68
    } else if h < 13.5 {
        0.82
    } else if h < 16.5 {
        0.65
    } else if h < 19.5 {
        1.0
    } else if h < 22.0 {
        0.58 - (h - 19.5) / 2.5 * 0.30
    } else {
        0.22
    }
}

/// Diurnal pedestrian density multiplier (`street-life.js::walkersAt`).
pub fn walkers_at(hour: f32) -> f32 {
    let h = hour.rem_euclid(24.0);
    if h < 5.0 {
        0.12
    } else if h < 7.0 {
        0.45
    } else if h < 11.0 {
        0.72
    } else if h < 13.5 {
        0.95
    } else if h < 17.0 {
        0.65
    } else if h < 21.0 {
        1.0
    } else if h < 23.0 {
        0.45
    } else {
        0.16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleKind {
    Vios,
    City,
    Morning,
    Fortuner,
    Vf8,
    Ranger,
    Xpander,
    Delivery,
    Taxi,
    Ambulance,
    Firetruck,
    Vf3,
    XanhSm,
    Bus,
    Scooter,
}

impl VehicleKind {
    pub const ALL: [VehicleKind; 15] = [
        Self::Vios,
        Self::City,
        Self::Morning,
        Self::Fortuner,
        Self::Vf8,
        Self::Ranger,
        Self::Xpander,
        Self::Delivery,
        Self::Taxi,
        Self::Ambulance,
        Self::Firetruck,
        Self::Vf3,
        Self::XanhSm,
        Self::Bus,
        Self::Scooter,
    ];

    pub const REGULAR_CAR_SPECS_11: [VehicleKind; 11] = [
        Self::Vios,
        Self::City,
        Self::Morning,
        Self::Fortuner,
        Self::Vf8,
        Self::Ranger,
        Self::Xpander,
        Self::Delivery,
        Self::Taxi,
        Self::Vf3,
        Self::XanhSm,
    ];

    pub const CAR_SPECS_13: [VehicleKind; 13] = [
        Self::Vios,
        Self::City,
        Self::Morning,
        Self::Fortuner,
        Self::Vf8,
        Self::Ranger,
        Self::Xpander,
        Self::Delivery,
        Self::Taxi,
        Self::Ambulance,
        Self::Firetruck,
        Self::Vf3,
        Self::XanhSm,
    ];

    fn kit_key(self) -> Option<&'static str> {
        match self {
            Self::Vios => Some("sedan"),
            Self::City => Some("sedan-sports"),
            Self::Morning => Some("hatchback-sports"),
            Self::Fortuner => Some("suv"),
            Self::Vf8 => Some("suv-luxury"),
            Self::Ranger => Some("truck"),
            Self::Xpander => Some("van"),
            Self::Delivery => Some("delivery"),
            Self::Taxi => Some("taxi"),
            Self::Ambulance => Some("ambulance"),
            Self::Firetruck => Some("firetruck"),
            Self::Vf3 | Self::XanhSm | Self::Bus | Self::Scooter => None,
        }
    }

    pub fn half_len(self) -> f32 {
        match self {
            Self::Scooter => 0.90,
            Self::Vf3 => 1.50,
            Self::Vios | Self::City | Self::Fortuner => 1.53,
            Self::Morning | Self::Vf8 => 1.71,
            Self::XanhSm => 1.76,
            Self::Xpander | Self::Taxi => 1.65,
            Self::Ranger => 1.77,
            Self::Delivery | Self::Ambulance => 1.95,
            Self::Firetruck => 2.04,
            Self::Bus => 3.75,
        }
    }

    pub fn paints(self) -> &'static [&'static str] {
        match self {
            Self::Vios => &["#F2F2F2", "#C9CED6", "#2B2F36", "#8E2B2B", "#5C6B7A"],
            Self::City => &["#F2F2F2", "#B3121E", "#3B3B3B", "#9AA2AD", "#1F3A5F"],
            Self::Morning => &["#F2F2F2", "#D9534F", "#F2C200", "#2E86DE", "#7FB77E"],
            Self::Fortuner => &["#F2F2F2", "#2B2F36", "#6B4F3A", "#8A939B"],
            Self::Vf8 => &["#F2F2F2", "#24272B", "#1F4E8C", "#9A1B2F", "#7FB7A8"],
            Self::Ranger => &["#E0662B", "#F2F2F2", "#2B2F36", "#1F4E8C"],
            Self::Xpander => &["#F2F2F2", "#B9BEC6", "#6B4F3A", "#2B2F36"],
            Self::Delivery => &["#F2F2F2", "#E0662B", "#2E86DE"],
            Self::Taxi => &["#1E9E4A", "#F5F5F5"],
            Self::Ambulance => &["#D62828"],
            Self::Firetruck => &["#C8102E"],
            Self::Vf3 => &["#F4D03F", "#7EC8E3", "#F2A7B8", "#B8D84A", "#F2F2F2", "#E0662B"],
            Self::XanhSm => &["#22B8BE"],
            Self::Bus => &["#2E9E4A", "#F0B323", "#D94B3D"],
            Self::Scooter => &["#D9534F", "#F2F2F2", "#2E86DE", "#3B3B3B", "#F2C200", "#7A1F2B", "#1E9E4A"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkyLoadKind {
    None,
    GrabFoodBox,
    Fridge,
    Ladder,
    GasCylinder,
    PottedTree,
    ChickenCage,
    StyrofoamStack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreetVendorKind {
    BanhMiCart,
    TraDaStall,
    GanhHangRong,
    LotterySeller,
}

#[derive(Component, Debug, Clone)]
pub struct CityVehicle {
    pub kind: VehicleKind,
    pub slot_frac: f32,
    pub lane_id: u32,
    pub axis_x: bool,
    pub dir: f32,
    pub base_lane_coord: f32,
    pub lane_coord: f32,
    pub pos: f32,
    pub half_len: f32,
    pub min_pos: f32,
    pub max_pos: f32,
    pub speed: f32,
    pub stop_cross: f32,
    pub sig_i: usize,
    pub sig_j: usize,
    /// All signalized crossings `(coord, sig_i, sig_j)` along this street (`street-life.js`).
    pub crossings: Vec<(f32, usize, usize)>,
    pub is_scooter: bool,
    pub is_siren: bool,
    pub siren_active: bool,
    pub siren_cooldown: f32,
    pub is_bus: bool,
    pub bus_stop_pos: f32,
    pub shade_offset: f32,
    pub temp_c: f32,
    pub wait_timer: f32,
    pub park_timer: f32,
    pub overtaking: bool,
}

#[derive(Component)]
pub struct RiderBackDecal;

#[derive(Component)]
pub struct SirenLightPair {
    pub is_red: bool,
}

#[derive(Component)]
pub struct VehicleNightBeam;

#[derive(Component)]
pub struct NinjaSunSuit;

#[derive(Component)]
pub struct StreetPedestrian {
    pub slot_frac: f32,
    pub axis_x: bool,
    pub dir: f32,
    pub side_coord: f32,
    pub pos: f32,
    pub min_pos: f32,
    pub max_pos: f32,
    pub speed: f32,
    pub phase: f32,
    pub cross_i: usize,
    pub cross_j: usize,
    pub cross_line: Option<f32>,
    pub waiting: bool,
}

#[derive(Component)]
pub struct StreetPedLeg {
    pub parent_ped: Entity,
    pub side: f32,
    pub phase: f32,
}

#[derive(Component)]
pub struct StreetPedHat;

#[derive(Component)]
pub struct StreetPedUmbrella;

#[derive(Component)]
pub struct StreetVendorProp {
    pub kind: StreetVendorKind,
    pub axis_x: bool,
    pub dir: f32,
    pub lane_coord: f32,
    pub pos: f32,
    pub min_pos: f32,
    pub max_pos: f32,
    pub speed: f32,
    pub phase: f32,
}

#[derive(Component)]
pub struct BusStopShelter {
    pub center: Vec3,
    pub half_extents: Vec2,
}

pub struct VehicleMeshPair {
    pub paint: Handle<Mesh>,
    pub rest: Handle<Mesh>,
}

#[derive(Deserialize)]
struct CarsCatalog {
    scale: f32,
    models: HashMap<String, CarModelJson>,
    wheel: PackedMeshJson,
}

#[derive(Deserialize)]
struct CarModelJson {
    paint: PackedMeshJson,
    rest: PackedMeshJson,
    wheels: Vec<WheelXformJson>,
    #[serde(rename = "box")]
    bounds: [f32; 6],
}

#[derive(Deserialize)]
struct PackedMeshJson {
    pos: String,
    nrm: String,
    col: String,
    idx: String,
    verts: usize,
}

#[derive(Deserialize)]
struct WheelXformJson {
    t: [f32; 3],
    r: [f32; 4],
    s: [f32; 3],
}

fn decode_b64(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

struct DecodedSubMesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

fn decode_packed(p: &PackedMeshJson) -> DecodedSubMesh {
    let pos_bytes = decode_b64(&p.pos);
    let nrm_bytes = decode_b64(&p.nrm);
    let col_bytes = decode_b64(&p.col);
    let idx_bytes = decode_b64(&p.idx);

    let mut positions = Vec::with_capacity(p.verts);
    for chunk in pos_bytes.chunks_exact(6) {
        let x = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 2000.0;
        let y = i16::from_le_bytes([chunk[2], chunk[3]]) as f32 / 2000.0;
        let z = i16::from_le_bytes([chunk[4], chunk[5]]) as f32 / 2000.0;
        positions.push([x, y, z]);
    }
    let mut normals = Vec::with_capacity(p.verts);
    for chunk in nrm_bytes.chunks_exact(3) {
        let nx = (chunk[0] as i8) as f32 / 127.0;
        let ny = (chunk[1] as i8) as f32 / 127.0;
        let nz = (chunk[2] as i8) as f32 / 127.0;
        normals.push(Vec3::new(nx, ny, nz).normalize_or_zero().to_array());
    }
    let mut colors = Vec::with_capacity(p.verts);
    for chunk in col_bytes.chunks_exact(3) {
        let lin = Color::srgb_u8(chunk[0], chunk[1], chunk[2]).to_linear();
        colors.push([lin.red, lin.green, lin.blue, 1.0]);
    }
    let mut indices = Vec::with_capacity(idx_bytes.len() / 2);
    for chunk in idx_bytes.chunks_exact(2) {
        indices.push(u16::from_le_bytes([chunk[0], chunk[1]]) as u32);
    }

    DecodedSubMesh {
        positions,
        normals,
        colors,
        indices,
    }
}

fn append_wheel_to_rest(
    dst: &mut DecodedSubMesh,
    wheel: &DecodedSubMesh,
    wf: &WheelXformJson,
    scale: f32,
) {
    let base = dst.positions.len() as u32;
    let q = Quat::from_xyzw(wf.r[0], wf.r[1], wf.r[2], wf.r[3]).normalize();
    let t = Vec3::from_array(wf.t);
    let s = Vec3::from_array(wf.s);
    for i in 0..wheel.positions.len() {
        let lp = Vec3::from_array(wheel.positions[i]) * s;
        let wp = q * lp + t;
        dst.positions.push([wp.z * scale, wp.y * scale, -wp.x * scale]);
        let wn = q * Vec3::from_array(wheel.normals[i]);
        dst.normals.push(Vec3::new(wn.z, wn.y, -wn.x).normalize_or_zero().to_array());
        dst.colors.push(wheel.colors[i]);
    }
    for &idx in &wheel.indices {
        dst.indices.push(base + idx);
    }
}

fn decoded_to_mesh(sub: DecodedSubMesh) -> Mesh {
    let uvs = vec![[0.0_f32, 0.0_f32]; sub.positions.len()];
    #[cfg(test)]
    let usages = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    #[cfg(not(test))]
    let usages = RenderAssetUsages::RENDER_WORLD;
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usages);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, sub.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, sub.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, sub.colors);
    mesh.insert_indices(Indices::U32(sub.indices));
    mesh
}

fn push_wheels_procedural(b: &mut StreetMeshBuilder, xs: &[f32], half_z: f32, r: f32, w: f32) {
    let rot = Quat::from_rotation_x(FRAC_PI_2);
    for &x in xs {
        for s in [-1.0_f32, 1.0] {
            b.push_cyl_rot(Vec3::new(x, r, s * half_z), r, r, w, 10, rot, "#16181C");
            b.push_cyl_rot(
                Vec3::new(x, r, s * half_z),
                r * 0.5,
                r * 0.5,
                w + 0.02,
                8,
                rot,
                "#AEB4BC",
            );
        }
    }
}

fn push_lights_procedural(b: &mut StreetMeshBuilder, front: f32, back: f32, y: f32, z: f32, w: f32) {
    for s in [-1.0_f32, 1.0] {
        b.push_box(Vec3::new(front, y, s * z), Vec3::new(0.05, 0.12, w), "#FFF4D6");
        b.push_box(Vec3::new(back, y + 0.04, s * z), Vec3::new(0.05, 0.12, w * 0.9), "#C0392B");
    }
}

fn build_procedural_vehicle(kind: VehicleKind) -> (Mesh, Mesh) {
    let mut body = StreetMeshBuilder::default();
    let mut trim = StreetMeshBuilder::default();
    match kind {
        VehicleKind::Vf3 => {
            body.push_box(Vec3::new(0.0, 0.66, 0.0), Vec3::new(2.96, 0.66, 1.60), "#FFFFFF");
            body.push_box(Vec3::new(-0.2, 1.66, 0.0), Vec3::new(2.04, 0.12, 1.56), "#FFFFFF");
            trim.push_box(Vec3::new(-0.2, 1.28, 0.0), Vec3::new(1.98, 0.64, 1.52), "#1C232B");
            trim.push_box(Vec3::new(0.0, 0.36, 0.0), Vec3::new(3.04, 0.20, 1.66), "#1E2125");
            trim.push_box(Vec3::new(1.0, 0.50, 0.0), Vec3::new(0.72, 0.32, 1.68), "#1E2125");
            trim.push_box(Vec3::new(-1.0, 0.50, 0.0), Vec3::new(0.72, 0.32, 1.68), "#1E2125");
            trim.push_box(Vec3::new(1.50, 0.92, 0.0), Vec3::new(0.04, 0.05, 1.24), "#F4F7FA");
            trim.push_box(Vec3::new(1.52, 0.50, 0.0), Vec3::new(0.03, 0.12, 0.32), "#F2F2F2");
            trim.push_box(Vec3::new(-1.52, 0.52, 0.0), Vec3::new(0.03, 0.12, 0.32), "#F2F2F2");
            push_wheels_procedural(&mut trim, &[1.0, -1.0], 0.74, 0.34, 0.24);
            push_lights_procedural(&mut trim, 1.50, -1.50, 0.74, 0.62, 0.24);
        }
        VehicleKind::XanhSm => {
            body.push_box(Vec3::new(0.0, 0.70, 0.0), Vec3::new(3.52, 0.56, 1.56), "#FFFFFF");
            body.push_box(Vec3::new(-0.26, 1.46, 0.0), Vec3::new(2.12, 0.10, 1.44), "#FFFFFF");
            trim.push_box(Vec3::new(-0.26, 1.18, 0.0), Vec3::new(2.20, 0.50, 1.46), "#1C232B");
            trim.push_box(Vec3::new(0.0, 0.38, 0.0), Vec3::new(3.56, 0.22, 1.60), "#1E2125");
            trim.push_box(Vec3::new(1.79, 0.44, 0.0), Vec3::new(0.04, 0.15, 0.34), "#F2C200");
            trim.push_box(Vec3::new(-1.79, 0.48, 0.0), Vec3::new(0.04, 0.15, 0.34), "#F2C200");
            trim.push_box(Vec3::new(1.77, 0.84, 0.0), Vec3::new(0.04, 0.05, 1.18), "#F4F7FA");
            push_wheels_procedural(&mut trim, &[1.14, -1.14], 0.72, 0.32, 0.22);
            push_lights_procedural(&mut trim, 1.77, -1.77, 0.68, 0.54, 0.24);
        }
        VehicleKind::Bus => {
            body.push_box(Vec3::new(0.0, 1.60, 0.0), Vec3::new(7.4, 2.46, 2.16), "#FFFFFF");
            trim.push_box(Vec3::new(-0.3, 2.10, 0.0), Vec3::new(6.6, 0.85, 2.20), "#22303D");
            trim.push_box(Vec3::new(3.71, 2.00, 0.0), Vec3::new(0.06, 1.25, 1.96), "#22303D");
            trim.push_box(Vec3::new(3.72, 2.64, 0.0), Vec3::new(0.07, 0.24, 1.38), "#FFB23F");
            trim.push_box(Vec3::new(-1.0, 2.94, 0.0), Vec3::new(2.2, 0.22, 1.36), "#C9CED6");
            trim.push_box(Vec3::new(0.0, 0.50, 0.0), Vec3::new(7.42, 0.30, 2.18), "#2B2F36");
            push_wheels_procedural(&mut trim, &[2.4, -2.3], 0.98, 0.46, 0.28);
            push_lights_procedural(&mut trim, 3.72, -3.72, 0.74, 0.78, 0.30);
        }
        VehicleKind::Scooter => {
            body.push_box_rot(Vec3::new(0.47, 0.74, 0.0), Vec3::new(0.16, 0.66, 0.42), Quat::from_rotation_z(0.22), "#FFFFFF");
            body.push_box(Vec3::new(0.57, 1.10, 0.0), Vec3::new(0.24, 0.15, 0.46), "#FFFFFF");
            body.push_box_rot(Vec3::new(0.66, 0.60, 0.0), Vec3::new(0.40, 0.07, 0.16), Quat::from_rotation_z(-0.35), "#FFFFFF");
            body.push_box(Vec3::new(-0.36, 0.62, 0.0), Vec3::new(0.86, 0.34, 0.34), "#FFFFFF");
            trim.push_box(Vec3::new(0.10, 0.36, 0.0), Vec3::new(0.52, 0.05, 0.34), "#3A3F47");
            trim.push_box(Vec3::new(-0.30, 0.84, 0.0), Vec3::new(0.76, 0.10, 0.32), "#1C1E22");
            trim.push_bar(Vec3::new(0.64, 0.30, 0.0), Vec3::new(0.55, 1.04, 0.0), 0.03, 6, "#2B2F36");
            trim.push_bar(Vec3::new(0.50, 1.13, -0.30), Vec3::new(0.50, 1.13, 0.30), 0.02, 6, "#2B2F36");
            trim.push_box(Vec3::new(0.69, 1.09, 0.0), Vec3::new(0.04, 0.07, 0.17), "#FFF4D6");
            trim.push_box(Vec3::new(-0.80, 0.72, 0.0), Vec3::new(0.04, 0.06, 0.18), "#C0392B");
            trim.push_box(Vec3::new(-0.81, 0.52, 0.0), Vec3::new(0.02, 0.09, 0.17), "#F2F2F2");
            let wrot = Quat::from_rotation_x(FRAC_PI_2);
            for x in [0.64_f32, -0.60] {
                trim.push_cyl_rot(Vec3::new(x, 0.28, 0.0), 0.28, 0.28, 0.10, 10, wrot, "#16181C");
                trim.push_cyl_rot(Vec3::new(x, 0.28, 0.0), 0.14, 0.14, 0.11, 8, wrot, "#AEB4BC");
            }
            trim.push_box(Vec3::new(-0.12, 0.96, 0.0), Vec3::new(0.24, 0.38, 0.34), "#2B3A4E");
            trim.push_sphere(Vec3::new(-0.10, 1.56, 0.0), Vec3::splat(0.135), "#EDC4A2");
            trim.push_sphere(Vec3::new(-0.11, 1.63, 0.0), Vec3::new(0.165, 0.12, 0.165), "#2B2F36");
            for s in [-1.0_f32, 1.0] {
                trim.push_bar(Vec3::new(-0.10, 1.38, s * 0.20), Vec3::new(0.47, 1.12, s * 0.27), 0.052, 6, "#3A5A8C");
                trim.push_bar(Vec3::new(-0.12, 0.98, s * 0.11), Vec3::new(0.22, 0.43, s * 0.14), 0.068, 6, "#2F3A4C");
            }
        }
        _ => unreachable!(),
    }
    (body.build(), trim.build())
}

fn build_ninja_suit_mesh(jacket_hex: &str) -> Mesh {
    let mut b = StreetMeshBuilder::default();
    b.push_box_rot(
        Vec3::new(-0.14, 1.20, 0.0),
        Vec3::new(0.35, 0.56, 0.46),
        Quat::from_rotation_z(-0.10),
        jacket_hex,
    );
    b.push_sphere(Vec3::new(-0.10, 1.58, 0.0), Vec3::splat(0.145), jacket_hex);
    b.push_box(Vec3::new(0.04, 1.04, 0.0), Vec3::new(0.42, 0.08, 0.45), jacket_hex);
    b.push_box(Vec3::new(0.25, 0.72, 0.0), Vec3::new(0.08, 0.62, 0.45), jacket_hex);
    // 5-petal pastel floral pattern dabs across jacket back & hood (`street-riders.js:42-50`)
    for (fx, fy, fz, col) in [
        (-0.32, 1.32, 0.08, "#E8708A"),
        (-0.32, 1.15, -0.09, "#6FA8DC"),
        (0.29, 0.80, 0.10, "#F2B544"),
        (0.29, 0.62, -0.10, "#9AC47A"),
    ] {
        b.push_sphere(Vec3::new(fx, fy, fz), Vec3::new(0.022, 0.045, 0.045), col);
    }
    b.push_box(Vec3::new(0.03, 1.60, 0.0), Vec3::new(0.04, 0.055, 0.22), "#15171A");
    b.build()
}

fn build_scooter_extra_mesh(pax: bool, load: BulkyLoadKind, livery_id: u8) -> Option<Mesh> {
    let mut b = StreetMeshBuilder::default();
    if livery_id == 1 {
        // Xanh SM cyan jacket + helmet
        b.push_box_rot(Vec3::new(-0.14, 1.20, 0.0), Vec3::new(0.33, 0.50, 0.42), Quat::from_rotation_z(-0.10), "#1FA9AF");
        b.push_sphere(Vec3::new(-0.11, 1.64, 0.0), Vec3::new(0.16, 0.11, 0.16), "#1FA9AF");
    } else if livery_id == 2 {
        // Grab green jacket + helmet
        b.push_box_rot(Vec3::new(-0.14, 1.20, 0.0), Vec3::new(0.33, 0.50, 0.42), Quat::from_rotation_z(-0.10), "#00B14F");
        b.push_sphere(Vec3::new(-0.11, 1.64, 0.0), Vec3::new(0.16, 0.11, 0.16), "#00B14F");
    }
    if pax && load == BulkyLoadKind::None {
        // Pillion passenger seated behind driver (`street-life.js:245`)
        b.push_box_rot(Vec3::new(-0.48, 1.18, 0.0), Vec3::new(0.28, 0.48, 0.36), Quat::from_rotation_z(-0.08), "#5B6CD8");
        b.push_sphere(Vec3::new(-0.47, 1.56, 0.0), Vec3::splat(0.13), "#EDC4A2");
        let pax_helmet = if livery_id == 1 { "#1FA9AF" } else if livery_id == 2 { "#00B14F" } else { "#F2F2F2" };
        b.push_sphere(Vec3::new(-0.48, 1.63, 0.0), Vec3::new(0.16, 0.11, 0.16), pax_helmet);
    }
    match load {
        BulkyLoadKind::None => {}
        BulkyLoadKind::GrabFoodBox => {
            b.push_box_rot(Vec3::new(-0.14, 1.20, 0.0), Vec3::new(0.33, 0.50, 0.42), Quat::from_rotation_z(-0.10), "#00B14F");
            b.push_sphere(Vec3::new(-0.11, 1.64, 0.0), Vec3::new(0.15, 0.11, 0.15), "#00B14F");
            b.push_box(Vec3::new(-0.68, 1.18, 0.0), Vec3::new(0.48, 0.48, 0.46), "#00B14F");
            b.push_box(Vec3::new(-0.68, 1.43, 0.0), Vec3::new(0.50, 0.05, 0.48), "#FFFFFF");
        }
        BulkyLoadKind::Fridge => {
            b.push_box(Vec3::new(-0.78, 1.52, 0.0), Vec3::new(0.60, 1.25, 0.62), "#E9EDF0");
            b.push_box(Vec3::new(-0.78, 1.25, 0.0), Vec3::new(0.62, 0.04, 0.64), "#2B2F36");
            b.push_box(Vec3::new(-0.78, 1.78, 0.0), Vec3::new(0.62, 0.04, 0.64), "#2B2F36");
        }
        BulkyLoadKind::Ladder => {
            for x in [-0.82_f32, -0.50] {
                b.push_box(Vec3::new(x, 1.0, 0.0), Vec3::new(0.05, 0.05, 2.4), "#C9CED6");
            }
            for k in -3..=3 {
                b.push_box(Vec3::new(-0.66, 1.0, k as f32 * 0.32), Vec3::new(0.32, 0.03, 0.04), "#AEB4BC");
            }
        }
        BulkyLoadKind::GasCylinder => {
            b.push_cyl(Vec3::new(0.13, 0.62, 0.0), 0.15, 0.15, 0.50, 10, "#C8102E");
            b.push_cyl(Vec3::new(0.13, 0.91, 0.0), 0.09, 0.15, 0.08, 10, "#C8102E");
            b.push_cyl(Vec3::new(0.13, 0.99, 0.0), 0.05, 0.05, 0.08, 8, "#5E6670");
        }
        BulkyLoadKind::PottedTree => {
            b.push_cyl(Vec3::new(-0.62, 1.06, 0.0), 0.24, 0.17, 0.32, 10, "#B5643C");
            b.push_cyl(Vec3::new(-0.62, 1.55, 0.0), 0.03, 0.045, 0.70, 6, "#6B4A33");
            b.push_sphere(Vec3::new(-0.62, 2.00, 0.0), Vec3::splat(0.42), "#4E8B3A");
            b.push_sphere(Vec3::new(-0.50, 2.28, 0.10), Vec3::splat(0.28), "#5E9B48");
            for k in 0..9 {
                let a = k as f32 * 2.1;
                b.push_sphere(
                    Vec3::new(-0.62 + a.cos() * 0.36, 1.95 + (k as f32 * 1.3).sin() * 0.28, a.sin() * 0.36),
                    Vec3::splat(0.04),
                    "#F28C28",
                );
            }
        }
        BulkyLoadKind::ChickenCage => {
            b.push_box(Vec3::new(-0.78, 0.92, 0.0), Vec3::new(0.60, 0.04, 1.10), "#C9A86A");
            b.push_box(Vec3::new(-0.78, 1.36, 0.0), Vec3::new(0.60, 0.04, 1.10), "#C9A86A");
            for s in [-0.52_f32, 0.0, 0.52] {
                b.push_box(Vec3::new(-1.05, 1.14, s), Vec3::new(0.03, 0.44, 0.03), "#B08D52");
                b.push_box(Vec3::new(-0.51, 1.14, s), Vec3::new(0.03, 0.44, 0.03), "#B08D52");
            }
            b.push_sphere(Vec3::new(-0.80, 1.08, -0.22), Vec3::new(0.14, 0.11, 0.11), "#F2F2F2");
            b.push_sphere(Vec3::new(-0.74, 1.08, 0.22), Vec3::new(0.14, 0.11, 0.11), "#B5703C");
        }
        BulkyLoadKind::StyrofoamStack => {
            // Exact 7-high strapped styrofoam stack (`street-riders.js:81-86`)
            for k in 0..7 {
                let kx = -0.82 + if k % 2 == 1 { 0.02 } else { -0.02 };
                let ky = 1.08 + k as f32 * 0.32;
                b.push_box(Vec3::new(kx, ky, 0.0), Vec3::new(0.50, 0.30, 0.60), "#F4F6F6");
                b.push_box(Vec3::new(-0.82, ky - 0.15, 0.0), Vec3::new(0.51, 0.015, 0.62), "#D6DADC");
            }
            for z in [-0.12_f32, 0.12] {
                b.push_box(Vec3::new(-0.56, 2.04, z), Vec3::new(0.02, 2.25, 0.06), "#2E6FD1");
            }
        }
    }
    if b.is_empty() {
        None
    } else {
        Some(b.build())
    }
}

/// Decodes ALL 11 Kenney Car Kit models + wheel from `cars.json` and builds procedural
/// VinFast VF3, Xanh SM, City Bus, and Scooter meshes, registering every mesh in `BackdropAssets`.
pub fn build_all_vehicle_meshes(
    meshes: &mut Assets<Mesh>,
    ba: &mut BackdropAssets,
) -> Vec<(VehicleKind, VehicleMeshPair)> {
    let catalog: CarsCatalog = serde_json::from_str(CARS_JSON).expect("embedded cars.json must parse");
    let wheel = decode_packed(&catalog.wheel);
    let mut out = Vec::with_capacity(VehicleKind::ALL.len());

    for kind in VehicleKind::ALL {
        let (paint_mesh, rest_mesh) = if let Some(key) = kind.kit_key() {
            let spec = catalog
                .models
                .get(key)
                .unwrap_or_else(|| panic!("cars.json missing model {key}"));
            let paint_sub = decode_packed(&spec.paint);
            let mut rest_sub = decode_packed(&spec.rest);
            for w in &spec.wheels {
                append_wheel_to_rest(&mut rest_sub, &wheel, w, catalog.scale);
            }
            let mut extra = StreetMeshBuilder::default();
            if kind == VehicleKind::Vf8 {
                let x = spec.bounds[3] + 0.01;
                let y = spec.bounds[4] * 0.56;
                extra.push_bar(Vec3::new(x, y - 0.06, 0.0), Vec3::new(x - 0.03, y, 0.68), 0.022, 4, "#F4FAFF");
                extra.push_bar(Vec3::new(x, y - 0.06, 0.0), Vec3::new(x - 0.03, y, -0.68), 0.022, 4, "#F4FAFF");
            } else if kind == VehicleKind::Ambulance {
                // Signature 115 red belt + white cross roof/doors
                extra.push_box(Vec3::new(-0.35, 0.92, 0.0), Vec3::new(2.55, 0.22, 1.84), "#D62828");
                extra.push_box(Vec3::new(-0.40, 2.02, 0.0), Vec3::new(0.75, 0.04, 0.24), "#D62828");
                extra.push_box(Vec3::new(-0.40, 2.02, 0.0), Vec3::new(0.24, 0.04, 0.75), "#D62828");
            }
            if !extra.is_empty() {
                let vf_base = rest_sub.positions.len() as u32;
                rest_sub.positions.extend(extra.positions);
                rest_sub.normals.extend(extra.normals);
                rest_sub.colors.extend(extra.colors);
                rest_sub.indices.extend(extra.indices.into_iter().map(|i| vf_base + i));
            }
            (decoded_to_mesh(paint_sub), decoded_to_mesh(rest_sub))
        } else {
            build_procedural_vehicle(kind)
        };
        let pair = VehicleMeshPair {
            paint: ba.add_mesh(meshes, paint_mesh),
            rest: ba.add_mesh(meshes, rest_mesh),
        };
        out.push((kind, pair));
    }
    out
}

fn draw_headlight_beam_surface() -> RgbaSurface {
    let mut c = Canvas2d::new(64, 128);
    c.linear_gradient_rect(
        0.0,
        0.0,
        64.0,
        128.0,
        (0.0, 128.0),
        (0.0, 0.0),
        &[
            (0.0, [255, 240, 200, 130]),
            (0.55, [255, 240, 200, 48]),
            (1.0, [255, 240, 200, 0]),
        ],
    );
    c.into_surface()
}

fn spawn_sidewalk_vendors(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    grid: &CityGridData,
    front_z: f32,
    right_x: f32,
) {
    let solid_mat = ba.mat(materials, "#FFFFFF", 0.65, 0.15);
    let glass_mat = ba.mat_blend(materials, "#D6ECF5", 0.34, 0.10, false);

    // 1. Bánh Mì Sài Gòn cart at front kerb park edge (`street-life.js:979-994`)
    let cart_pos = Vec3::new(grid.sb.x0 - 3.6, PAVE_Y, front_z + STREET_W * 0.5 + 0.55);
    let mut cb = StreetMeshBuilder::default();
    for sz in [-0.30_f32, 0.30] {
        cb.push_cyl_rot(
            Vec3::new(-0.38, 0.17, sz),
            0.17,
            0.17,
            0.05,
            10,
            Quat::from_rotation_x(FRAC_PI_2),
            "#22252A",
        );
    }
    cb.push_box(Vec3::new(0.55, 0.15, 0.0), Vec3::new(0.04, 0.30, 0.04), "#5E6670");
    // Stainless steel Bánh Mì cart cabinet with red lower stripe
    cb.push_box(Vec3::new(0.0, 0.58, 0.0), Vec3::new(1.30, 0.55, 0.60), "#D4D9DF");
    cb.push_box(Vec3::new(0.0, 0.42, 0.0), Vec3::new(1.32, 0.14, 0.62), "#C8102E");
    cb.push_box(Vec3::new(0.0, 0.87, 0.0), Vec3::new(1.36, 0.04, 0.66), "#E5EAEF");
    for (kx, kz) in [(-0.55_f32, -0.24), (-0.55, 0.24), (0.55, -0.24), (0.55, 0.24)] {
        cb.push_box(Vec3::new(kx, 1.12, kz), Vec3::new(0.025, 0.46, 0.025), "#5E6670");
        cb.push_box(Vec3::new(kx, 1.56, kz * 0.2), Vec3::new(0.03, 0.65, 0.03), "#5E6670");
    }
    for i in 0..6 {
        cb.push_sphere(
            Vec3::new(-0.35 + (i % 3) as f32 * 0.30, 0.95 + (i / 3) as f32 * 0.05, if i < 3 { -0.1 } else { 0.12 }),
            Vec3::new(0.14, 0.048, 0.054),
            "#D9A441",
        );
    }
    cb.push_box(Vec3::new(0.0, 1.84, 0.0), Vec3::new(1.18, 0.28, 0.04), "#FFE45C");
    // Seller beside cart with nón lá
    cb.push_box(Vec3::new(0.98, 0.98, 0.05), Vec3::new(0.26, 0.54, 0.36), "#5B6CD8");
    cb.push_box(Vec3::new(0.98, 0.35, 0.05), Vec3::new(0.24, 0.70, 0.24), "#363D4C");
    cb.push_sphere(Vec3::new(0.98, 1.46, 0.05), Vec3::splat(0.13), "#E8C2A0");
    cb.push_cyl(Vec3::new(0.98, 1.66, 0.05), 0.02, 0.24, 0.18, 10, "#E5D49C");
    let cmesh = ba.add_mesh(meshes, cb.build());
    let gmesh = ba.add_mesh(meshes, Mesh::from(Cuboid::new(1.12, 0.42, 0.50)));
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        StreetVendorProp {
            kind: StreetVendorKind::BanhMiCart,
            axis_x: true,
            dir: 1.0,
            lane_coord: cart_pos.z,
            pos: cart_pos.x,
            min_pos: cart_pos.x,
            max_pos: cart_pos.x,
            speed: 0.0,
            phase: 0.0,
        },
        Mesh3d(cmesh),
        MeshMaterial3d(solid_mat.clone()),
        Transform::from_translation(cart_pos),
    ));
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        Mesh3d(gmesh),
        MeshMaterial3d(glass_mat),
        Transform::from_translation(cart_pos + Vec3::new(0.0, 1.11, 0.0)),
    ));

    // 2. Trà Đá stall across front-right park corner (`street-life.js:996-1024`)
    let stall_pos = Vec3::new(right_x + STREET_W * 0.5 + 1.8, PAVE_Y, front_z - STREET_W * 0.5 - 2.4);
    let mut tb = StreetMeshBuilder::default();
    for tx in [-0.65_f32, 0.75] {
        tb.push_box(Vec3::new(tx, 0.42, 0.0), Vec3::new(0.56, 0.04, 0.56), "#2F6FB5");
        for (lx, lz) in [(-0.24, -0.24), (-0.24, 0.24), (0.24, -0.24), (0.24, 0.24)] {
            tb.push_box(Vec3::new(tx + lx, 0.20, lz), Vec3::new(0.04, 0.40, 0.04), "#2F6FB5");
        }
        tb.push_cyl(Vec3::new(tx, 0.48, 0.0), 0.035, 0.03, 0.08, 8, "#C98A3A");
    }
    let stools = ["#D62F2F", "#2E6FD1", "#D62F2F", "#2E6FD1", "#F2C200", "#D62F2F"];
    let seat_coords = [(-1.15_f32, 0.0), (-0.65, -0.55), (-0.15, 0.05), (0.75, 0.55), (1.25, 0.0), (0.25, 0.0)];
    for (i, (sx, sz)) in seat_coords.iter().enumerate() {
        tb.push_cyl(Vec3::new(*sx, 0.15, *sz), 0.15, 0.13, 0.30, 10, stools[i]);
        // Seated local customer
        tb.push_box(Vec3::new(*sx, 0.52, *sz), Vec3::new(0.24, 0.42, 0.32), if i % 2 == 0 { "#3F7CC4" } else { "#D64550" });
        tb.push_sphere(Vec3::new(*sx, 0.86, *sz), Vec3::splat(0.12), "#EDC4A2");
    }
    tb.push_cyl(Vec3::new(0.25, 0.48, -0.55), 0.12, 0.12, 0.36, 10, "#C0392B");
    let tmesh = ba.add_mesh(meshes, tb.build());
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        StreetVendorProp {
            kind: StreetVendorKind::TraDaStall,
            axis_x: true,
            dir: 1.0,
            lane_coord: stall_pos.z,
            pos: stall_pos.x,
            min_pos: stall_pos.x,
            max_pos: stall_pos.x,
            speed: 0.0,
            phase: 1.2,
        },
        Mesh3d(tmesh),
        MeshMaterial3d(solid_mat.clone()),
        Transform::from_translation(stall_pos),
    ));

    // 3. Two walking Gánh hàng rong fruit pole vendors (`street-life.js:864-868`)
    for k in 0..2 {
        let mut gb = StreetMeshBuilder::default();
        gb.push_box(Vec3::new(0.0, 0.98, 0.0), Vec3::new(0.26, 0.52, 0.36), if k == 0 { "#8E5B9A" } else { "#C9A227" });
        gb.push_box(Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.22, 0.72, 0.24), "#2B2F36");
        gb.push_sphere(Vec3::new(0.0, 1.46, 0.0), Vec3::splat(0.13), "#EDC4A2");
        gb.push_cyl(Vec3::new(0.0, 1.66, 0.0), 0.02, 0.24, 0.18, 10, "#E5D49C");
        gb.push_bar(Vec3::new(-0.82, 1.28, 0.22), Vec3::new(0.82, 1.28, 0.22), 0.022, 6, "#C9A86A");
        let fruits = ["#F28C28", "#F2C200", "#7DBB3C", "#D9442B"];
        for bx in [-0.76_f32, 0.76] {
            gb.push_bar(Vec3::new(bx, 1.28, 0.22), Vec3::new(bx, 0.74, 0.22), 0.01, 4, "#8A6A4A");
            gb.push_cyl(Vec3::new(bx, 0.66, 0.22), 0.23, 0.18, 0.16, 10, "#B98A4E");
            for (fi, fc) in fruits.iter().enumerate() {
                let a = fi as f32 * 1.5;
                gb.push_sphere(Vec3::new(bx + a.cos() * 0.10, 0.78, 0.22 + a.sin() * 0.10), Vec3::splat(0.065), fc);
            }
        }
        let gmesh = ba.add_mesh(meshes, gb.build());
        let axis_x = k == 0;
        let lane_coord = if axis_x { front_z + STREET_W * 0.5 + 0.9 } else { right_x + STREET_W * 0.5 + 0.9 };
        let init = -10.0 + k as f32 * 16.0;
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            StreetVendorProp {
                kind: StreetVendorKind::GanhHangRong,
                axis_x,
                dir: if k == 0 { 1.0 } else { -1.0 },
                lane_coord,
                pos: init,
                min_pos: -18.0,
                max_pos: 20.0,
                speed: 0.75,
                phase: k as f32 * 2.1,
            },
            Mesh3d(gmesh),
            MeshMaterial3d(solid_mat.clone()),
            Transform::from_translation(if axis_x { Vec3::new(init, PAVE_Y, lane_coord) } else { Vec3::new(lane_coord, PAVE_Y, init) }),
        ));
    }

    // 4. Two roaming lottery ticket sellers (`street-life.js:869-870`)
    for k in 0..2 {
        let mut lb = StreetMeshBuilder::default();
        lb.push_box(Vec3::new(0.0, 0.98, 0.0), Vec3::new(0.24, 0.52, 0.34), if k == 0 { "#3F7CC4" } else { "#D64550" });
        lb.push_box(Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.22, 0.72, 0.22), "#363D4C");
        lb.push_sphere(Vec3::new(0.0, 1.46, 0.0), Vec3::splat(0.125), "#EDC4A2");
        lb.push_box(Vec3::new(0.05, 0.86, 0.20), Vec3::new(0.18, 0.14, 0.08), "#3B3B3B");
        for (i, tc) in ["#E8473B", "#2E86DE", "#F2C200", "#2A9D8F", "#E8742A"].iter().enumerate() {
            lb.push_box_rot(
                Vec3::new(0.30, 1.10, 0.04 + (i as f32 - 2.0) * 0.015),
                Vec3::new(0.008, 0.14, 0.07),
                Quat::from_rotation_x((i as f32 - 2.0) * 0.22),
                tc,
            );
        }
        let lmesh = ba.add_mesh(meshes, lb.build());
        let axis_x = k == 1;
        let lane_coord = if axis_x { front_z + STREET_W * 0.5 + 1.25 } else { right_x + STREET_W * 0.5 + 1.25 };
        let init = -6.0 + k as f32 * 14.0;
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            StreetVendorProp {
                kind: StreetVendorKind::LotterySeller,
                axis_x,
                dir: if k == 0 { -1.0 } else { 1.0 },
                lane_coord,
                pos: init,
                min_pos: -18.0,
                max_pos: 20.0,
                speed: 0.90,
                phase: 1.5 + k as f32 * 2.0,
            },
            Mesh3d(lmesh),
            MeshMaterial3d(solid_mat.clone()),
            Transform::from_translation(if axis_x { Vec3::new(init, PAVE_Y, lane_coord) } else { Vec3::new(lane_coord, PAVE_Y, init) }),
        ));
    }
}

/// Preserves original 7-argument entrypoint for callers/tests using default `Medium` quality.
pub fn spawn_street_traffic(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    grid: &CityGridData,
    signs_mat: Handle<StandardMaterial>,
    temp_c: f32,
) {
    spawn_street_traffic_inner(
        commands,
        meshes,
        materials,
        None,
        ba,
        grid,
        signs_mat,
        temp_c,
        EffectiveQuality::Medium,
        false,
    );
}

/// Full Task 4 spawner scaling fleet size to `QualityProfile::max_vehicles` (`166`/`96`/`36`),
/// applying `grab.svg` & `xanh-sm.svg` SVG decals, night beams, floral sun-suits,
/// 64 signal-obeying articulated pedestrians, and 4 street vendor setups.
#[allow(clippy::too_many_arguments)]
pub fn spawn_street_traffic_with_quality(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ba: &mut BackdropAssets,
    brands: &mut BrandRegistry,
    grid: &CityGridData,
    signs_mat: Handle<StandardMaterial>,
    temp_c: f32,
    quality: EffectiveQuality,
    night: bool,
) {
    spawn_street_traffic_inner(
        commands,
        meshes,
        materials,
        Some((images, brands)),
        ba,
        grid,
        signs_mat,
        temp_c,
        quality,
        night,
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_street_traffic_inner(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    mut tex_ctx: Option<(&mut Assets<Image>, &mut BrandRegistry)>,
    ba: &mut BackdropAssets,
    grid: &CityGridData,
    signs_mat: Handle<StandardMaterial>,
    temp_c: f32,
    quality: EffectiveQuality,
    night: bool,
) {
    let mut rng = CityRng::new(2026_7711);
    let catalog = build_all_vehicle_meshes(meshes, ba);
    let mesh_map: HashMap<VehicleKind, &VehicleMeshPair> =
        catalog.iter().map(|(k, p)| (*k, p)).collect();
    let trim_mat = ba.mat(materials, "#FFFFFF", 0.45, 0.25);

    let (decal_mat, beam_mat) = if let Some((ref mut images, ref mut brands)) = tex_ctx {
        let sheet = brands.load_vehicle_decal_sheet();
        let d_img = ba.upload_image(images, sheet);
        let d_mat = ba.add_material(
            materials,
            StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: Some(d_img),
                perceptual_roughness: 0.72,
                ..default()
            },
        );
        let b_img = ba.upload_image(images, draw_headlight_beam_surface());
        let b_mat = ba.add_material(
            materials,
            StandardMaterial {
                base_color: Color::srgba(1.0, 0.95, 0.78, 0.55),
                base_color_texture: Some(b_img),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                depth_bias: -1.0,
                ..default()
            },
        );
        (d_mat, b_mat)
    } else {
        (
            ba.mat(materials, "#22B8BE", 0.7, 0.0),
            ba.mat_blend(materials, "#FFF4D6", 0.25, 0.5, true),
        )
    };

    let front_z = grid
        .zs
        .iter()
        .copied()
        .find(|&z| (z - (grid.sb.z1 + STREET_W * 0.5)).abs() < 1.0)
        .unwrap_or(16.2);
    let right_x = grid
        .xs
        .iter()
        .copied()
        .find(|&x| (x - (grid.sb.x1 + STREET_W * 0.5)).abs() < 1.0)
        .unwrap_or(18.0);
    let back_z = grid
        .zs
        .iter()
        .copied()
        .find(|&z| (z - (grid.sb.z0 - STREET_W * 0.5)).abs() < 1.0)
        .unwrap_or(-13.8);
    let left_x = grid
        .xs
        .iter()
        .copied()
        .find(|&x| (x - (grid.sb.x0 - STREET_W * 0.5)).abs() < 1.0)
        .unwrap_or(-12.0);

    let shade_offset = if temp_c >= 33.0 { 3.2 } else { 0.0 };

    // Bus stop shelter along front avenue kerb
    let bus_stop_x = grid.office_mid.x + 2.5;
    let bus_on_far_kerb = grid.layout.is_hq();
    let kerb_z = if bus_on_far_kerb {
        front_z + STREET_W * 0.5
    } else {
        front_z - STREET_W * 0.5
    };
    let s_dir = if bus_on_far_kerb { 1.0_f32 } else { -1.0_f32 };
    let mut stop_b = StreetMeshBuilder::default();
    stop_b.push_box(Vec3::new(bus_stop_x, PAVE_Y + 2.35, kerb_z + s_dir * 0.55), Vec3::new(3.0, 0.08, 0.92), "#1F4E8C");
    for dx in [-1.35_f32, 1.35] {
        stop_b.push_box(Vec3::new(bus_stop_x + dx, PAVE_Y + 1.15, kerb_z + s_dir * 0.85), Vec3::new(0.08, 2.3, 0.08), "#5E6670");
    }
    stop_b.push_box(Vec3::new(bus_stop_x, PAVE_Y + 0.44, kerb_z + s_dir * 0.72), Vec3::new(2.1, 0.06, 0.34), "#C9CED6");
    stop_b.push_cyl(Vec3::new(bus_stop_x + 1.85, PAVE_Y + 1.15, kerb_z + s_dir * 0.35), 0.03, 0.03, 2.3, 8, "#2B2F36");
    stop_b.push_box(Vec3::new(bus_stop_x + 1.85, PAVE_Y + 2.15, kerb_z + s_dir * 0.35), Vec3::new(0.45, 0.55, 0.06), "#1E6FD1");
    let stop_mat = ba.mat(materials, "#FFFFFF", 0.55, 0.2);
    if let Some(stop_e) = stop_b.spawn(commands, meshes, ba, stop_mat) {
        commands.entity(stop_e).insert(BusStopShelter {
            center: Vec3::new(bus_stop_x, PAVE_Y, kerb_z + s_dir * 0.55),
            half_extents: Vec2::new(2.0, 0.46),
        });
    }

    let beacon_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.11)));
    let siren_red = ba.mat_emissive(materials, "#FF261B", 3.2);
    let siren_blue = ba.mat_emissive(materials, "#2484FF", 3.2);
    let head_pt_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.08)));
    let head_pt_mat = ba.mat_emissive(materials, "#FFF2C8", 2.8);
    let tail_pt_mat = ba.mat_emissive(materials, "#FF2620", 2.4);
    let car_beam_mesh = ba.add_mesh(meshes, Mesh::from(Rectangle::new(2.6, 5.0)));
    let moto_beam_mesh = ba.add_mesh(meshes, Mesh::from(Rectangle::new(1.3, 3.2)));
    let decal_door_q = ba.atlas_quad(meshes, 512.0, 256.0, 0.0, 0.0, 256.0, 128.0);
    let decal_box_q = ba.atlas_quad(meshes, 512.0, 256.0, 256.0, 128.0, 256.0, 128.0);
    let decal_xsm_q = ba.atlas_quad(meshes, 512.0, 256.0, 256.0, 0.0, 256.0, 128.0);
    let decal_grab_q = ba.atlas_quad(meshes, 512.0, 256.0, 0.0, 128.0, 256.0, 128.0);

    // Collect valid city lanes around all streets outside superblock interior
    let mut lane_defs: Vec<(u32, bool, f32, f32, f32)> = Vec::new();
    let mut next_id = 0u32;
    for &z in &grid.zs {
        if z > grid.sb.z0 + 0.1 && z < grid.sb.z1 - 0.1 {
            continue;
        }
        for dir in [1.0_f32, -1.0] {
            lane_defs.push((next_id, true, dir, z + dir * 1.15, z));
            next_id += 1;
        }
    }
    for &x in &grid.xs {
        if x > grid.sb.x0 + 0.1 && x < grid.sb.x1 - 0.1 {
            continue;
        }
        for dir in [1.0_f32, -1.0] {
            lane_defs.push((next_id, false, dir, x - dir * 1.15, x));
            next_id += 1;
        }
    }

    // Core hero 22 roster + scaled remaining vehicles up to `max_vehicles` (`166` / `96` / `36`)
    let target_vehicles = quality.profile().max_vehicles;
    let pastel_suits = ["#F6C9D4", "#CFE3F5", "#F4E3B5", "#D7EFD2", "#E6D5F2"];
    let loads = [
        BulkyLoadKind::GrabFoodBox,
        BulkyLoadKind::GasCylinder,
        BulkyLoadKind::Fridge,
        BulkyLoadKind::Ladder,
        BulkyLoadKind::PottedTree,
        BulkyLoadKind::ChickenCage,
        BulkyLoadKind::StyrofoamStack,
    ];
    let hero_specs: [(VehicleKind, bool, f32, f32, f32, f32, bool, BulkyLoadKind); 22] = [
        (VehicleKind::Vf3, true, 1.0, front_z + 1.05, -24.0, 5.4, false, BulkyLoadKind::None),
        (VehicleKind::XanhSm, true, 1.0, front_z + 1.05, -8.0, 6.2, false, BulkyLoadKind::None),
        (VehicleKind::Vf8, true, -1.0, front_z - 1.05, 6.0, 6.0, false, BulkyLoadKind::None),
        (VehicleKind::Bus, true, -1.0, front_z - 1.05, 22.0, 4.5, false, BulkyLoadKind::None),
        (VehicleKind::Vios, false, 1.0, right_x - 1.05, -16.0, 5.8, false, BulkyLoadKind::None),
        (VehicleKind::City, false, 1.0, right_x - 1.05, 4.0, 6.4, false, BulkyLoadKind::None),
        (VehicleKind::Morning, false, -1.0, right_x + 1.05, 18.0, 5.6, false, BulkyLoadKind::None),
        (VehicleKind::Fortuner, false, -1.0, right_x + 1.05, -2.0, 5.9, false, BulkyLoadKind::None),
        (VehicleKind::Ranger, true, 1.0, back_z + 1.05, -18.0, 5.5, false, BulkyLoadKind::None),
        (VehicleKind::Xpander, true, -1.0, back_z - 1.05, 12.0, 5.3, false, BulkyLoadKind::None),
        (VehicleKind::Delivery, false, 1.0, left_x - 1.05, -14.0, 4.9, false, BulkyLoadKind::None),
        (VehicleKind::Taxi, false, -1.0, left_x + 1.05, 10.0, 6.2, false, BulkyLoadKind::None),
        (VehicleKind::Ambulance, true, 1.0, front_z + 0.15, -30.0, 7.8, false, BulkyLoadKind::None),
        (VehicleKind::Firetruck, false, -1.0, right_x + 0.15, 28.0, 7.2, false, BulkyLoadKind::None),
        (VehicleKind::Scooter, true, 1.0, front_z + 1.55, -14.0, 5.6, false, BulkyLoadKind::GrabFoodBox),
        (VehicleKind::Scooter, true, -1.0, front_z - 1.55, 14.0, 5.2, true, BulkyLoadKind::GasCylinder),
        (VehicleKind::Scooter, false, 1.0, right_x - 1.55, -10.0, 5.4, true, BulkyLoadKind::Fridge),
        (VehicleKind::Scooter, false, -1.0, right_x + 1.55, 8.0, 5.0, false, BulkyLoadKind::Ladder),
        (VehicleKind::Scooter, true, 1.0, front_z + 1.55, 4.0, 5.1, false, BulkyLoadKind::PottedTree),
        (VehicleKind::Scooter, false, 1.0, right_x - 1.55, 12.0, 4.9, false, BulkyLoadKind::ChickenCage),
        (VehicleKind::Scooter, true, -1.0, front_z - 1.55, -4.0, 5.3, false, BulkyLoadKind::StyrofoamStack),
        (VehicleKind::Scooter, false, 1.0, right_x - 1.55, -18.0, 5.7, true, BulkyLoadKind::GrabFoodBox),
    ];

    let x_lo = grid.xs.first().copied().unwrap_or(-60.0) - 8.0;
    let x_hi = grid.xs.last().copied().unwrap_or(60.0) + 8.0;
    let z_lo = grid.zs.first().copied().unwrap_or(-60.0) - 8.0;
    let z_hi = grid.zs.last().copied().unwrap_or(60.0) + 8.0;
    let beam_vis = if night { Visibility::Inherited } else { Visibility::Hidden };
    let ninja_vis = if !night { Visibility::Inherited } else { Visibility::Hidden };

    let nearest_idx = |coords: &[f32], target: f32| -> usize {
        coords
            .iter()
            .enumerate()
            .min_by(|a, b| (*a.1 - target).abs().partial_cmp(&(*b.1 - target).abs()).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0)
    };

    for idx in 0..target_vehicles {
        let (kind, axis_x, dir, lane_coord, init_pos, speed, ninja, load) = if idx < hero_specs.len() {
            hero_specs[idx]
        } else {
            let l_idx = idx % lane_defs.len().max(1);
            let (_, ax, d, lc, _) = lane_defs[l_idx];
            let k = if idx % 10 < 6 {
                VehicleKind::Scooter
            } else {
                VehicleKind::REGULAR_CAR_SPECS_11[(idx * 7) % VehicleKind::REGULAR_CAR_SPECS_11.len()]
            };
            let span_lo = if ax { x_lo } else { z_lo };
            let span_hi = if ax { x_hi } else { z_hi };
            let slot_pos = span_lo + ((idx as f32 * 0.618_034).fract()) * (span_hi - span_lo);
            let is_n = k == VehicleKind::Scooter && idx % 6 == 0;
            let ld = if k == VehicleKind::Scooter && idx % 5 == 0 {
                loads[(idx / 5) % loads.len()]
            } else {
                BulkyLoadKind::None
            };
            let lc_s = if k == VehicleKind::Scooter { lc + d * 0.40 } else { lc };
            (k, ax, d, lc_s, slot_pos, 4.8 + (idx % 5) as f32 * 0.5, is_n, ld)
        };

        let lane_id = lane_defs
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let da = if a.1 == axis_x { (a.3 - lane_coord).abs() + if a.2 == dir { 0.0 } else { 10.0 } } else { 999.0 };
                let db = if b.1 == axis_x { (b.3 - lane_coord).abs() + if b.2 == dir { 0.0 } else { 10.0 } } else { 999.0 };
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i as u32)
            .unwrap_or(0);

        let pair = mesh_map[&kind];
        let paints = kind.paints();
        let livery_id = if kind == VehicleKind::Scooter {
            if load == BulkyLoadKind::GrabFoodBox { 2 } else if idx % 5 == 1 { 1 } else if idx % 5 == 2 { 2 } else { 0 }
        } else {
            0
        };
        let paint_hex = if livery_id == 1 { "#22B8BE" } else { paints[idx % paints.len()] };
        let paint_mat = ba.mat(materials, paint_hex, 0.32, 0.25);

        let is_siren = matches!(kind, VehicleKind::Ambulance | VehicleKind::Firetruck);
        let is_scooter = kind == VehicleKind::Scooter;
        let is_bus = kind == VehicleKind::Bus;
        let half_len = kind.half_len();
        let yaw = if axis_x {
            if dir > 0.0 { 0.0 } else { PI }
        } else if dir > 0.0 {
            -FRAC_PI_2
        } else {
            FRAC_PI_2
        };
        let min_pos = if axis_x { x_lo.min(-64.0) } else { z_lo.min(-64.0) };
        let max_pos = if axis_x { x_hi.max(64.0) } else { z_hi.max(64.0) };
        let start_pos = if is_siren {
            if dir > 0.0 { min_pos - 30.0 } else { max_pos + 30.0 }
        } else {
            init_pos
        };
        let world_pos = if axis_x {
            Vec3::new(start_pos, GY, lane_coord)
        } else {
            Vec3::new(lane_coord, GY, start_pos)
        };
        let stop_cross = if axis_x { right_x } else { front_z };
        let (sig_i, sig_j) = if axis_x {
            (nearest_idx(&grid.xs, stop_cross), nearest_idx(&grid.zs, lane_coord))
        } else {
            (nearest_idx(&grid.xs, lane_coord), nearest_idx(&grid.zs, stop_cross))
        };
        // Collect ALL signalized crossings along this street so vehicles stop at EVERY red/amber intersection
        let mut crossings: Vec<(f32, usize, usize)> = if axis_x {
            let j_idx = nearest_idx(&grid.zs, lane_coord);
            let z_st = grid.zs[j_idx];
            grid.xs
                .iter()
                .enumerate()
                .filter(|&(_, &x)| !grid.sb.contains(x, z_st))
                .map(|(i_idx, &x)| (x, i_idx, j_idx))
                .collect()
        } else {
            let i_idx = nearest_idx(&grid.xs, lane_coord);
            let x_st = grid.xs[i_idx];
            grid.zs
                .iter()
                .enumerate()
                .filter(|&(_, &z)| !grid.sb.contains(x_st, z))
                .map(|(j_idx, &z)| (z, i_idx, j_idx))
                .collect()
        };
        if crossings.is_empty() {
            crossings.push((stop_cross, sig_i, sig_j));
        }
        let slot_frac = idx as f32 / target_vehicles.max(1) as f32;
        let siren_cooldown = if kind == VehicleKind::Ambulance { 1620.0 } else { 2280.0 };

        let root = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                CityVehicle {
                    kind,
                    slot_frac,
                    lane_id,
                    axis_x,
                    dir,
                    base_lane_coord: lane_coord,
                    lane_coord,
                    pos: start_pos,
                    half_len,
                    min_pos,
                    max_pos,
                    speed,
                    stop_cross,
                    sig_i,
                    sig_j,
                    crossings,
                    is_scooter,
                    is_siren,
                    siren_active: false,
                    siren_cooldown,
                    is_bus,
                    bus_stop_pos: bus_stop_x,
                    shade_offset: if is_scooter { shade_offset } else { 0.0 },
                    temp_c,
                    wait_timer: 0.0,
                    park_timer: 0.0,
                    overtaking: false,
                },
                Transform::from_translation(world_pos).with_rotation(Quat::from_rotation_y(yaw)),
                if is_siren { Visibility::Hidden } else { Visibility::Inherited },
            ))
            .id();

        let paint_child = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                Mesh3d(pair.paint.clone()),
                MeshMaterial3d(paint_mat),
                Transform::IDENTITY,
            ))
            .id();
        let rest_child = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                Mesh3d(pair.rest.clone()),
                MeshMaterial3d(trim_mat.clone()),
                Transform::IDENTITY,
            ))
            .id();
        commands.entity(root).add_children(&[paint_child, rest_child]);

        // Xanh SM car door SVG decals (`grab.svg` / `xanh-sm.svg`)
        if kind == VehicleKind::XanhSm {
            for s in [-1.0_f32, 1.0] {
                let d = commands
                    .spawn((
                        WorldEntity,
                        BackdropEntity,
                        Mesh3d(decal_door_q.clone()),
                        MeshMaterial3d(decal_mat.clone()),
                        Transform::from_xyz(0.28, 0.78, s * 0.79)
                            .with_scale(Vec3::new(0.84, 0.40, 1.0))
                            .with_rotation(if s > 0.0 { Quat::IDENTITY } else { Quat::from_rotation_y(PI) }),
                    ))
                    .id();
                commands.entity(root).add_child(d);
            }
        }

        // Night headlight/taillight emissive dots + 2.6×5.0m ground beam quad (`street-life.js:1172`)
        let beam_z_scale = if is_scooter { 1.0 } else { 1.0 };
        let _ = beam_z_scale;
        let bmesh = if is_scooter { moto_beam_mesh.clone() } else { car_beam_mesh.clone() };
        let hx = half_len * 0.96;
        let hy = if is_scooter { 1.09 } else { 0.72 };
        let bz_w = if is_scooter { 0.0 } else { 0.56 };
        let hl_a = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                VehicleNightBeam,
                Mesh3d(head_pt_mesh.clone()),
                MeshMaterial3d(head_pt_mat.clone()),
                Transform::from_xyz(hx, hy, bz_w),
                beam_vis,
            ))
            .id();
        let tl_a = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                VehicleNightBeam,
                Mesh3d(head_pt_mesh.clone()),
                MeshMaterial3d(tail_pt_mat.clone()),
                Transform::from_xyz(-hx, hy, bz_w),
                beam_vis,
            ))
            .id();
        let ground_beam = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                VehicleNightBeam,
                Mesh3d(bmesh),
                MeshMaterial3d(beam_mat.clone()),
                Transform::from_xyz(hx + if is_scooter { 1.6 } else { 2.5 }, 0.04, 0.0)
                    .with_rotation(Quat::from_euler(EulerRot::YXZ, FRAC_PI_2, -FRAC_PI_2, 0.0)),
                beam_vis,
            ))
            .id();
        commands.entity(root).add_children(&[hl_a, tl_a, ground_beam]);

        if is_scooter {
            let pax = livery_id != 0 && load == BulkyLoadKind::None && (idx % 2 == 0);
            if let Some(extra_mesh) = build_scooter_extra_mesh(pax, load, livery_id) {
                let h = ba.add_mesh(meshes, extra_mesh);
                let extra_child = commands
                    .spawn((
                        WorldEntity,
                        BackdropEntity,
                        Mesh3d(h),
                        MeshMaterial3d(trim_mat.clone()),
                        Transform::IDENTITY,
                    ))
                    .id();
                commands.entity(root).add_child(extra_child);
            }
            if ninja {
                let s_mesh = ba.add_mesh(meshes, build_ninja_suit_mesh(pastel_suits[idx % pastel_suits.len()]));
                let n_child = commands
                    .spawn((
                        WorldEntity,
                        BackdropEntity,
                        NinjaSunSuit,
                        Mesh3d(s_mesh),
                        MeshMaterial3d(trim_mat.clone()),
                        Transform::IDENTITY,
                        ninja_vis,
                    ))
                    .id();
                commands.entity(root).add_child(n_child);
            }
            if livery_id == 1 || livery_id == 2 {
                let d_q = if load == BulkyLoadKind::GrabFoodBox {
                    decal_box_q.clone()
                } else if livery_id == 1 {
                    decal_xsm_q.clone()
                } else {
                    decal_grab_q.clone()
                };
                let d_back = commands
                    .spawn((
                        WorldEntity,
                        BackdropEntity,
                        RiderBackDecal,
                        Mesh3d(d_q),
                        MeshMaterial3d(decal_mat.clone()),
                        Transform::from_xyz(if load == BulkyLoadKind::GrabFoodBox { -0.93 } else { -0.32 }, 1.24, 0.0)
                            .with_rotation(Quat::from_rotation_y(-FRAC_PI_2))
                            .with_scale(Vec3::new(0.32, 0.16, 1.0)),
                    ))
                    .id();
                commands.entity(root).add_child(d_back);
            }
        }

        if is_siren {
            let (ly, lz, rect, sign_y) = if kind == VehicleKind::Ambulance {
                (1.74, 0.36, [256.0, 256.0, 256.0, 128.0], 1.38)
            } else {
                (1.98, 0.56, [0.0, 384.0, 256.0, 128.0], 1.24)
            };
            let red_e = commands
                .spawn((
                    WorldEntity,
                    BackdropEntity,
                    SirenLightPair { is_red: true },
                    Mesh3d(beacon_mesh.clone()),
                    MeshMaterial3d(siren_red.clone()),
                    Transform::from_xyz(0.95, ly, lz),
                ))
                .id();
            let blue_e = commands
                .spawn((
                    WorldEntity,
                    BackdropEntity,
                    SirenLightPair { is_red: false },
                    Mesh3d(beacon_mesh.clone()),
                    MeshMaterial3d(siren_blue.clone()),
                    Transform::from_xyz(0.95, ly, -lz),
                ))
                .id();
            let side_p = spawn_backdrop_uv_quad(
                commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, rect,
                Vec3::new(-0.6, sign_y, 0.94), Vec2::new(1.22, 0.48), Quat::IDENTITY,
            );
            let side_n = spawn_backdrop_uv_quad(
                commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, rect,
                Vec3::new(-0.6, sign_y, -0.94), Vec2::new(1.22, 0.48), Quat::from_rotation_y(PI),
            );
            commands.entity(root).add_children(&[red_e, blue_e, side_p, side_n]);
        }
    }

    // Articulated signal-obeying pedestrians scaled by quality (`64` High, `44` Medium, `28` Low)
    let target_peds = match quality {
        EffectiveQuality::High => 64,
        EffectiveQuality::Medium => 44,
        EffectiveQuality::Low => 28,
    };
    let ped_looks = [
        ("#E8742A", "#3A332E"),
        ("#3F7CC4", "#2B2420"),
        ("#F2F2F2", "#1E1A18"),
        ("#2A9D8F", "#211C18"),
        ("#D64550", "#241E1A"),
        ("#F28FA8", "#3B2618"),
    ];
    let body_meshes: Vec<Handle<Mesh>> = ped_looks
        .iter()
        .map(|&(s, h)| {
            let mut b = StreetMeshBuilder::default();
            b.push_box(Vec3::new(0.0, 0.98, 0.0), Vec3::new(0.24, 0.54, 0.36), s);
            b.push_sphere(Vec3::new(0.0, 1.40, 0.0), Vec3::splat(0.13), "#E8C2A0");
            b.push_sphere(Vec3::new(-0.02, 1.45, 0.0), Vec3::new(0.135, 0.10, 0.135), h);
            ba.add_mesh(meshes, b.build())
        })
        .collect();
    let leg_mesh = {
        let mut b = StreetMeshBuilder::default();
        b.push_box(Vec3::new(0.0, -0.34, 0.0), Vec3::new(0.13, 0.68, 0.13), "#363D4C");
        b.push_box(Vec3::new(0.03, -0.66, 0.0), Vec3::new(0.20, 0.07, 0.14), "#1E2125");
        ba.add_mesh(meshes, b.build())
    };
    let hat_mesh = {
        let mut b = StreetMeshBuilder::default();
        b.push_cyl(Vec3::new(0.0, 1.57, 0.0), 0.02, 0.24, 0.18, 12, "#E3C88B");
        ba.add_mesh(meshes, b.build())
    };
    let umb_mesh = {
        let mut b = StreetMeshBuilder::default();
        b.push_cyl(Vec3::new(0.0, 1.72, 0.0), 0.015, 0.015, 0.72, 6, "#2B2F36");
        b.push_cyl(Vec3::new(0.0, 2.08, 0.0), 0.04, 0.52, 0.22, 10, "#2E86DE");
        ba.add_mesh(meshes, b.build())
    };
    let ped_mat = ba.mat(materials, "#FFFFFF", 0.78, 0.0);

    let ped_tracks: [(bool, f32, f32, f32, f32, Option<f32>); 6] = [
        (true, 1.0, front_z + STREET_W * 0.5 + 0.85, -36.0, 38.0, None),
        (true, -1.0, front_z + STREET_W * 0.5 + 1.45, -34.0, 36.0, None),
        (false, 1.0, right_x + STREET_W * 0.5 + 0.85, -32.0, 38.0, None),
        (false, -1.0, right_x + STREET_W * 0.5 + 1.45, -30.0, 34.0, None),
        // Crossings with explicit kerb stop coordinates
        (false, 1.0, right_x + STREET_W * 0.5 + 1.3, front_z - 5.2, front_z + 5.2, Some(front_z - 3.6)),
        (true, 1.0, front_z + STREET_W * 0.5 + 1.3, right_x - 5.2, right_x + 5.2, Some(right_x - 3.6)),
    ];
    let cx_i = nearest_idx(&grid.xs, right_x);
    let cz_j = nearest_idx(&grid.zs, front_z);

    for p_idx in 0..target_peds {
        let (axis_x, dir, side_coord, min_p, max_p, cross_line) = ped_tracks[p_idx % ped_tracks.len()];
        let frac = ((p_idx as f32 * 0.381_966 + rng.next_f32() * 0.1).fract()).clamp(0.02, 0.98);
        let init = min_p + (max_p - min_p) * frac;
        let world_p = if axis_x {
            Vec3::new(init, PAVE_Y, side_coord)
        } else {
            Vec3::new(side_coord, PAVE_Y, init)
        };
        let yaw = if axis_x {
            if dir > 0.0 { 0.0 } else { PI }
        } else if dir > 0.0 {
            -FRAC_PI_2
        } else {
            FRAC_PI_2
        };
        let root = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                StreetPedestrian {
                    slot_frac: p_idx as f32 / target_peds.max(1) as f32,
                    axis_x,
                    dir,
                    side_coord,
                    pos: init,
                    min_pos: min_p,
                    max_pos: max_p,
                    speed: 1.05 + (p_idx % 4) as f32 * 0.14,
                    phase: p_idx as f32 * 0.85,
                    cross_i: cx_i,
                    cross_j: cz_j,
                    cross_line,
                    waiting: false,
                },
                Mesh3d(body_meshes[p_idx % body_meshes.len()].clone()),
                MeshMaterial3d(ped_mat.clone()),
                Transform::from_translation(world_p).with_rotation(Quat::from_rotation_y(yaw)),
                Visibility::Inherited,
            ))
            .id();

        for side in [-1.0_f32, 1.0] {
            let leg = commands
                .spawn((
                    WorldEntity,
                    BackdropEntity,
                    StreetPedLeg {
                        parent_ped: root,
                        side,
                        phase: p_idx as f32 * 0.85,
                    },
                    Mesh3d(leg_mesh.clone()),
                    MeshMaterial3d(ped_mat.clone()),
                    Transform::from_xyz(0.0, 0.70, side * 0.09),
                ))
                .id();
            commands.entity(root).add_child(leg);
        }
        if p_idx % 5 == 0 {
            let hat = commands
                .spawn((
                    WorldEntity,
                    BackdropEntity,
                    StreetPedHat,
                    Mesh3d(hat_mesh.clone()),
                    MeshMaterial3d(ped_mat.clone()),
                    Transform::IDENTITY,
                ))
                .id();
            commands.entity(root).add_child(hat);
        }
        let umb = commands
            .spawn((
                WorldEntity,
                BackdropEntity,
                StreetPedUmbrella,
                Mesh3d(umb_mesh.clone()),
                MeshMaterial3d(ped_mat.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
            ))
            .id();
        commands.entity(root).add_child(umb);
    }

    spawn_sidewalk_vendors(commands, meshes, materials, ba, grid, front_z, right_x);
}

type TrafficVisFlagsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static SirenLightPair>,
        Option<&'static VehicleNightBeam>,
        Option<&'static NinjaSunSuit>,
        Option<&'static StreetPedHat>,
        Option<&'static StreetPedUmbrella>,
        &'static mut Visibility,
    ),
>;

#[derive(SystemParam)]
pub struct TrafficAnimParams<'w, 's> {
    time: Res<'w, Time>,
    lighting: Option<Res<'w, LightingState>>,
    clock_override: Option<Res<'w, StreetClockOverride>>,
    life: Option<Res<'w, OfficeLifeState>>,
    fp: Option<Res<'w, FirstPersonController>>,
    traffic_state: Option<Res<'w, StreetTrafficState>>,
    audio: Option<ResMut<'w, SfxEngine>>,
    sets: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, (&'static mut CityVehicle, &'static mut Transform, &'static mut Visibility)>,
            Query<'w, 's, (&'static mut StreetPedestrian, &'static mut Transform, &'static mut Visibility)>,
            Query<'w, 's, (&'static StreetPedLeg, &'static mut Transform)>,
            Query<'w, 's, (&'static mut StreetVendorProp, &'static mut Transform, &'static mut Visibility)>,
            TrafficVisFlagsQuery<'w, 's>,
        ),
    >,
}

/// Zero-allocation Update system advancing bumper-gap-sorted traffic, periodic 25–45 min offstage
/// 115/114 siren dispatches, multi-crossing red+amber stops, `busy_at`/`walkers_at` diurnal scaling,
/// night beams, dry-daytime ninja sun-suits & >=33°C shade stops, 64 articulated pedestrians, & vendors.
pub fn animate_street_traffic_system(
    mut p: TrafficAnimParams,
    mut lane_scratch: Local<Vec<(u32, f32, f32, bool)>>,
    mut ped_wait_flags: Local<Vec<(f32, bool)>>,
) {
    let dt = p.time.delta_secs().min(0.05);
    let t = p.time.elapsed_secs();
    let is_night = p.lighting.as_deref().is_some_and(LightingState::is_night);
    let hour = p
        .clock_override
        .as_deref()
        .map(|ov| ov.hour)
        .or_else(|| {
            p.lighting
                .as_deref()
                .map(|l| l.photo_hour.unwrap_or(if is_night { 22.5 } else { 11.0 }))
        })
        .unwrap_or(11.0);
    let busy_cap = busy_at(hour);
    let walker_cap = walkers_at(hour);
    let rain = p.life.as_deref().map_or(0.0, |l| l.rain_intensity);
    let temp_c = p.life.as_deref().and_then(|l| l.temp_c).unwrap_or(31.0);
    let walker = p
        .traffic_state
        .as_deref()
        .and_then(|s| s.walker_pos)
        .or_else(|| p.fp.as_deref().and_then(|fp| fp.on_street.then_some(fp.pos)));
    let shade_active = should_seek_sun_shade(is_night, rain, temp_c, hour);

    // 1. Collect active (lane_id, signed_pos, half_len, is_siren) + advance all vehicles
    lane_scratch.clear();
    let mut siren_spot: Option<(bool, Vec2)> = None;
    let mut trigger_siren_sfx = false;
    {
        let mut vehicles = p.sets.p0();
        for (v, _, _) in vehicles.iter() {
            let on_road = if v.is_siren {
                v.siren_active
            } else {
                v.slot_frac <= busy_cap
            };
            if !on_road {
                continue;
            }
            lane_scratch.push((v.lane_id, v.pos * v.dir, v.half_len, v.is_siren));
            if v.is_siren && v.siren_active && siren_spot.is_none() {
                let wp = if v.axis_x {
                    Vec2::new(v.pos, v.lane_coord)
                } else {
                    Vec2::new(v.lane_coord, v.pos)
                };
                siren_spot = Some((v.axis_x, wp));
            }
        }
        lane_scratch.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        });

        for (mut v, mut tf, mut vis) in vehicles.iter_mut() {
            if v.is_siren {
                if !v.siren_active {
                    v.siren_cooldown -= dt;
                    if v.siren_cooldown <= 0.0 {
                        v.siren_active = true;
                        v.pos = if v.dir > 0.0 { v.min_pos } else { v.max_pos };
                        trigger_siren_sfx = true;
                    } else {
                        *vis = Visibility::Hidden;
                        continue;
                    }
                }
                *vis = Visibility::Inherited;
            } else if v.slot_frac > busy_cap {
                *vis = Visibility::Hidden;
                continue;
            } else {
                *vis = Visibility::Inherited;
            }

            let s_self = v.pos * v.dir;
            let start = lane_scratch.partition_point(|e| e.0 < v.lane_id);
            let end = lane_scratch.partition_point(|e| e.0 <= v.lane_id);
            let mut dist_to_lead: Option<f32> = None;
            for &(lid, s_other, other_hl, _) in &lane_scratch[start..end] {
                if lid != v.lane_id {
                    break;
                }
                let gap = s_other - s_self - v.half_len - other_hl;
                if gap > 0.05 && gap < 32.0 {
                    dist_to_lead = Some(dist_to_lead.map_or(gap, |g| g.min(gap)));
                    break;
                }
            }

            let mut target_lane = v.base_lane_coord;
            let mut siren_cap = v.speed;
            v.overtaking = false;
            if !v.is_siren
                && let Some((s_ax, s_wp)) = siren_spot
                && s_ax == v.axis_x
            {
                let self_wp = if v.axis_x {
                    Vec2::new(v.pos, v.base_lane_coord)
                } else {
                    Vec2::new(v.base_lane_coord, v.pos)
                };
                if self_wp.distance(s_wp) < 28.0 {
                    let kerb_push = if v.axis_x { v.dir * 0.55 } else { -v.dir * 0.55 };
                    target_lane = v.base_lane_coord + kerb_push;
                    siren_cap = v.speed * 0.35;
                }
            } else if !v.is_siren
                && !v.is_bus
                && dist_to_lead.is_some_and(|g| (2.0..5.2).contains(&g))
                && v.park_timer <= 0.0
            {
                let pass_shift = if v.axis_x { -v.dir * 0.38 } else { v.dir * 0.38 };
                target_lane = v.base_lane_coord + pass_shift;
                v.overtaking = true;
            }
            v.lane_coord += (target_lane - v.lane_coord) * (dt * 4.5).clamp(0.0, 1.0);

            let eff_shade = if v.is_scooter && shade_active {
                if v.shade_offset > 0.0 {
                    v.shade_offset
                } else if temp_c >= 33.0 {
                    3.2
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let mut red_stop_dist: Option<f32> = None;
            if !v.is_siren {
                for &(cross_coord, ci, cj) in &v.crossings {
                    let stop_line = cross_coord - v.dir * (4.8 + eff_shade);
                    let d_stop = (stop_line - v.pos) * v.dir - v.half_len;
                    if !(-0.2..18.0).contains(&d_stop) {
                        continue;
                    }
                    let sig = signal_color_of(signal_phase(ci, cj, t, v.axis_x));
                    if matches!(sig, SignalColor::Red | SignalColor::Amber) {
                        let clamped = d_stop.max(0.0);
                        red_stop_dist = Some(red_stop_dist.map_or(clamped, |prev| prev.min(clamped)));
                    }
                }
            }
            if let Some(w_pos) = walker {
                let self_along =
                    if v.axis_x { w_pos.x - v.pos } else { w_pos.y - v.pos } * v.dir - v.half_len;
                let across = if v.axis_x {
                    (w_pos.y - v.lane_coord).abs()
                } else {
                    (w_pos.x - v.lane_coord).abs()
                };
                if across < 1.6 && (0.0..12.0).contains(&self_along) {
                    dist_to_lead = Some(dist_to_lead.map_or(self_along - 0.8, |g| g.min(self_along - 0.8)));
                }
            }

            let mut cur_speed = compute_safe_vehicle_speed(siren_cap, dist_to_lead, red_stop_dist);
            if v.is_bus {
                let dist_bus = (v.bus_stop_pos - v.pos).abs();
                if dist_bus < 0.40 && v.wait_timer < 4.0 {
                    v.wait_timer += dt;
                    cur_speed = 0.0;
                } else if dist_bus > 2.2 {
                    v.wait_timer = 0.0;
                }
            }

            v.pos += v.dir * cur_speed * dt;
            if v.is_siren {
                if (v.dir > 0.0 && v.pos > v.max_pos) || (v.dir < 0.0 && v.pos < v.min_pos) {
                    v.siren_active = false;
                    v.siren_cooldown = 1800.0;
                    *vis = Visibility::Hidden;
                }
            } else if v.pos > v.max_pos {
                v.pos = v.min_pos;
            } else if v.pos < v.min_pos {
                v.pos = v.max_pos;
            }
            if v.axis_x {
                tf.translation.x = v.pos;
                tf.translation.z = v.lane_coord;
            } else {
                tf.translation.x = v.lane_coord;
                tf.translation.z = v.pos;
            }
        }
    }
    if trigger_siren_sfx
        && let Some(eng) = p.audio.as_deref_mut()
    {
        eng.play_sfx(SfxKind::Siren);
    }

    // 2. Toggle siren lights, night headlight beams, dry-daytime ninja sun-suits, hats & umbrellas
    let flip = ((t * 3.0) as u32) % 2 == 0;
    let night_vis = if is_night { Visibility::Inherited } else { Visibility::Hidden };
    let ninja_vis = if !is_night && rain < 0.05 { Visibility::Inherited } else { Visibility::Hidden };
    let raining = rain > 0.05;
    for (siren, beam, ninja, hat, umb, mut vis) in p.sets.p4().iter_mut() {
        if let Some(s) = siren {
            *vis = if (s.is_red && flip) || (!s.is_red && !flip) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        } else if beam.is_some() {
            *vis = night_vis;
        } else if ninja.is_some() {
            *vis = ninja_vis;
        } else if umb.is_some() {
            *vis = if raining { Visibility::Inherited } else { Visibility::Hidden };
        } else if hat.is_some() {
            *vis = if !raining { Visibility::Inherited } else { Visibility::Hidden };
        }
    }

    // 3. Advance pedestrians & track waiting entities so legs freeze at red lights
    ped_wait_flags.clear();
    for (mut ped, mut tf, mut vis) in p.sets.p1().iter_mut() {
        if ped.slot_frac > walker_cap {
            *vis = Visibility::Hidden;
            ped.waiting = true;
            ped_wait_flags.push((ped.phase, true));
            continue;
        }
        *vis = Visibility::Inherited;
        let waiting = ped.cross_line.is_some_and(|line| {
            let d = (line - ped.pos).abs();
            d < 0.9
                && signal_color_of(signal_phase(ped.cross_i, ped.cross_j, t, !ped.axis_x))
                    != SignalColor::Green
        });
        ped.waiting = waiting;
        ped_wait_flags.push((ped.phase, waiting));
        if !waiting {
            ped.pos += ped.dir * ped.speed * dt;
            if ped.pos > ped.max_pos {
                ped.pos = ped.max_pos;
                ped.dir = -1.0;
            } else if ped.pos < ped.min_pos {
                ped.pos = ped.min_pos;
                ped.dir = 1.0;
            }
        }
        let bob = if waiting { 0.0 } else { (t * 7.5 + ped.phase).sin().abs() * 0.035 };
        let yaw = if ped.axis_x {
            if ped.dir > 0.0 { 0.0 } else { PI }
        } else if ped.dir > 0.0 {
            -FRAC_PI_2
        } else {
            FRAC_PI_2
        };
        if ped.axis_x {
            tf.translation = Vec3::new(ped.pos, PAVE_Y + bob, ped.side_coord);
        } else {
            tf.translation = Vec3::new(ped.side_coord, PAVE_Y + bob, ped.pos);
        }
        tf.rotation = Quat::from_rotation_y(yaw);
    }

    // Freeze legs for waiting/hidden pedestrians (`StreetPedLeg`)
    for (leg, mut tf) in p.sets.p2().iter_mut() {
        let waiting = ped_wait_flags
            .iter()
            .find(|(ph, _)| (*ph - leg.phase).abs() < 1e-4)
            .is_some_and(|(_, w)| *w);
        let swing = if waiting {
            0.0
        } else {
            (t * 7.5 + leg.phase).sin() * 0.45 * leg.side
        };
        tf.rotation = Quat::from_rotation_z(swing);
    }

    let dry = rain < 0.05;
    for (mut ven, mut tf, mut vis) in p.sets.p3().iter_mut() {
        let h = hour.rem_euclid(24.0);
        let active = match ven.kind {
            StreetVendorKind::BanhMiCart => (6.0..10.5).contains(&h) || (15.0..20.5).contains(&h),
            StreetVendorKind::TraDaStall => dry && (6.5..23.0).contains(&h),
            StreetVendorKind::GanhHangRong => dry && (6.0..19.0).contains(&h),
            StreetVendorKind::LotterySeller => dry && (8.0..21.0).contains(&h),
        };
        *vis = if active { Visibility::Inherited } else { Visibility::Hidden };
        if !active || ven.speed <= 0.01 {
            continue;
        }
        let resting = ((t + ven.phase) % 16.0) < 4.0;
        if !resting {
            ven.pos += ven.dir * ven.speed * dt;
            if ven.pos > ven.max_pos {
                ven.pos = ven.max_pos;
                ven.dir = -1.0;
            } else if ven.pos < ven.min_pos {
                ven.pos = ven.min_pos;
                ven.dir = 1.0;
            }
        }
        let bob = if resting { 0.0 } else { (t * 6.0 + ven.phase).sin().abs() * 0.03 };
        let yaw = if ven.axis_x {
            if ven.dir > 0.0 { 0.0 } else { PI }
        } else if ven.dir > 0.0 {
            -FRAC_PI_2
        } else {
            FRAC_PI_2
        };
        if ven.axis_x {
            tf.translation = Vec3::new(ven.pos, PAVE_Y + bob, ven.lane_coord);
        } else {
            tf.translation = Vec3::new(ven.lane_coord, PAVE_Y + bob, ven.pos);
        }
        tf.rotation = Quat::from_rotation_y(yaw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrops::BackdropEntity;
    use crate::layout::{LayoutSpec, OfficeLayout};
    use crate::street::city_grid::spawn_city_grid;
    use std::path::PathBuf;

    #[test]
    fn traffic_builds_meshes_for_all_13_vehicle_specs_plus_bus_and_scooter_and_purges_cleanly() {
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut ba = BackdropAssets::default();

        let built = build_all_vehicle_meshes(&mut meshes, &mut ba);
        assert_eq!(built.len(), VehicleKind::ALL.len());
        for kind in VehicleKind::CAR_SPECS_13 {
            let pair = built
                .iter()
                .find(|(k, _)| *k == kind)
                .map(|(_, p)| p)
                .unwrap_or_else(|| panic!("missing vehicle kind {kind:?}"));
            let paint_m = meshes.get(&pair.paint).expect("paint mesh present");
            let rest_m = meshes.get(&pair.rest).expect("rest mesh present");
            assert!(paint_m.count_vertices() > 12, "{kind:?} paint verts");
            assert!(rest_m.count_vertices() > 12, "{kind:?} rest verts");
        }

        ba.purge(&mut meshes, &mut materials, &mut images);
        assert_eq!(meshes.len(), 0, "all vehicle meshes must purge cleanly");
    }

    #[test]
    fn traffic_spawns_vehicles_sirens_pedestrians_and_purges_zero_leaks() {
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut brands = BrandRegistry::new(assets_dir);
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
                        let signs_mat = ba.mat(&mut mats, "#FFFFFF", 0.5, 0.0);
                        spawn_street_traffic_with_quality(
                            &mut cmds,
                            &mut meshes,
                            &mut mats,
                            &mut imgs,
                            &mut ba,
                            &mut brands,
                            &grid,
                            signs_mat,
                            35.0,
                            EffectiveQuality::High,
                            true,
                        );
                    });
                });
            });
        });
        world.flush();

        assert_eq!(world.query::<&CityVehicle>().iter(&world).count(), 166);
        assert!(world.query::<&SirenLightPair>().iter(&world).count() >= 4);
        assert_eq!(world.query::<&StreetPedestrian>().iter(&world).count(), 64);
        assert!(world.query::<&VehicleNightBeam>().iter(&world).count() >= 166);
        assert!(world.query::<&StreetVendorProp>().iter(&world).count() == 6);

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
    fn vehicles_halt_behind_lead_bumper_and_never_seek_sun_shade_at_night_or_in_rain() {
        assert_eq!(compute_safe_vehicle_speed(8.0, Some(1.1), None), 0.0);
        assert!(compute_safe_vehicle_speed(8.0, Some(9.0), None) > 5.0);
        assert!(!should_seek_sun_shade(true, 0.0, 35.0, 22.0), "must NEVER seek sun shade at night");
        assert!(!should_seek_sun_shade(false, 0.5, 35.0, 13.0), "must NEVER seek sun shade in rain");
        assert!(should_seek_sun_shade(false, 0.0, 34.5, 13.0));
    }

    #[test]
    fn ambulance_stays_offstage_between_siren_runs_and_keeps_red_paint() {
        assert_eq!(
            VehicleKind::Ambulance.paints(),
            &["#D62828"],
            "Ambulance must keep #D62828 kit stripe paint (never painted white)"
        );

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut brands = BrandRegistry::new(assets_dir);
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
                        let signs_mat = ba.mat(&mut mats, "#FFFFFF", 0.5, 0.0);
                        spawn_street_traffic_with_quality(
                            &mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &mut brands,
                            &grid, signs_mat, 31.0, EffectiveQuality::Medium, false,
                        );
                    });
                });
            });
        });
        world.flush();

        let sirens: Vec<(&CityVehicle, &Visibility)> = world
            .query::<(&CityVehicle, &Visibility)>()
            .iter(&world)
            .filter(|(v, _)| v.is_siren)
            .collect();
        assert_eq!(sirens.len(), 2, "only the 2 emergency vehicles (115/114) should be sirens");
        for (v, vis) in sirens {
            assert!(!v.siren_active, "siren vehicles must stay offstage between 25-45 min runs");
            assert_eq!(*vis, Visibility::Hidden, "offstage siren vehicles must be hidden");
            assert!(
                (1500.0..=2700.0).contains(&v.siren_cooldown),
                "siren cooldown must be 25-45 min, got {}",
                v.siren_cooldown
            );
        }
    }

    #[test]
    fn vehicles_stop_at_multiple_red_crossings_and_scale_with_hour() {
        assert!(busy_at(18.0) > 0.9, "rush hour 18:00 must be near peak density");
        assert!(busy_at(3.0) < 0.25, "03:00 AM traffic must scale way down");
        assert!(walkers_at(19.0) > walkers_at(3.0) * 4.0);

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut brands = BrandRegistry::new(assets_dir);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<Image>::default())
            .insert_resource(BackdropAssets::default())
            .insert_resource(StreetClockOverride {
                hour: 3.0,
                weekday: chrono::Weekday::Wed,
                is_lunar_1_or_15: false,
            })
            .add_systems(Update, animate_street_traffic_system);

        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
                        let mut cmds = world.commands();
                        let grid = spawn_city_grid(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &spec, false);
                        let signs_mat = ba.mat(&mut mats, "#FFFFFF", 0.5, 0.0);
                        spawn_street_traffic_with_quality(
                            &mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &mut brands,
                            &grid, signs_mat, 31.0, EffectiveQuality::Medium, false,
                        );
                    });
                });
            });
        });
        app.update();

        let multi_cross_count = app
            .world_mut()
            .query::<&CityVehicle>()
            .iter(app.world())
            .filter(|v| v.crossings.len() >= 3 && v.min_pos <= -62.0 && v.max_pos >= 62.0)
            .count();
        assert!(multi_cross_count >= 50, "vehicles must track multiple crossings & wrap beyond ±62m");

        let vis_3am = app
            .world_mut()
            .query::<(&CityVehicle, &Visibility)>()
            .iter(app.world())
            .filter(|(_, vis)| **vis == Visibility::Inherited)
            .count();

        app.world_mut().resource_mut::<StreetClockOverride>().hour = 18.0;
        app.update();
        let vis_6pm = app
            .world_mut()
            .query::<(&CityVehicle, &Visibility)>()
            .iter(app.world())
            .filter(|(_, vis)| **vis == Visibility::Inherited)
            .count();
        assert!(
            vis_6pm > vis_3am * 3,
            "18:00 rush hour ({vis_6pm}) must have >3x active vehicles vs 03:00 AM ({vis_3am})"
        );
    }

    #[test]
    fn grab_back_decal_faces_rider_back_and_waiting_pedestrians_stop_legs() {
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut brands = BrandRegistry::new(assets_dir);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<Image>::default())
            .insert_resource(BackdropAssets::default())
            .add_systems(Update, animate_street_traffic_system);

        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
                        let mut cmds = world.commands();
                        let grid = spawn_city_grid(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &spec, false);
                        let signs_mat = ba.mat(&mut mats, "#FFFFFF", 0.5, 0.0);
                        spawn_street_traffic_with_quality(
                            &mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &mut brands,
                            &grid, signs_mat, 31.0, EffectiveQuality::Medium, false,
                        );
                    });
                });
            });
        });
        app.world_mut().flush();

        // Check every RiderBackDecal sits centered at z = 0.0 facing -X (`-FRAC_PI_2`)
        let decals: Vec<Transform> = app
            .world_mut()
            .query_filtered::<&Transform, With<RiderBackDecal>>()
            .iter(app.world())
            .copied()
            .collect();
        assert!(!decals.is_empty(), "must spawn Grab/XanhSM RiderBackDecal quads");
        for tf in decals {
            assert!(tf.translation.z.abs() < 1e-4, "back decal must center on z=0, got {}", tf.translation.z);
            let fwd = tf.rotation * Vec3::Z;
            assert!(
                fwd.x < -0.95,
                "back decal normal (+Z local) must face rider back (-X), got {fwd:?}"
            );
        }

        // Force a crossing pedestrian right at its kerb during red light and verify legs freeze
        let ped_ent = app
            .world_mut()
            .query::<(Entity, &mut StreetPedestrian)>()
            .iter_mut(app.world_mut())
            .find_map(|(e, mut ped)| {
                let line = ped.cross_line?;
                ped.pos = line;
                ped.slot_frac = 0.0;
                Some(e)
            })
            .expect("must have crossing pedestrian");
        // Advance time until that pedestrian's crossing signal is not green
        for step in 0..25 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs(1));
            app.update();
            let waiting = app.world().get::<StreetPedestrian>(ped_ent).unwrap().waiting;
            if waiting {
                let legs: Vec<Quat> = app
                    .world_mut()
                    .query::<(&StreetPedLeg, &Transform)>()
                    .iter(app.world())
                    .filter(|(l, _)| l.parent_ped == ped_ent)
                    .map(|(_, tf)| tf.rotation)
                    .collect();
                assert_eq!(legs.len(), 2);
                for rot in legs {
                    assert!(
                        rot.angle_between(Quat::IDENTITY) < 1e-4,
                        "waiting pedestrian leg must freeze at 0 swing (step {step}), got {rot:?}"
                    );
                }
                return;
            }
        }
        panic!("pedestrian never encountered a non-green signal across 25s cycle");
    }
}
