//! All 10 city-selectable walk-in 3D ground-floor Vietnamese shops (`shops.js`, `shop-cong.js`,
//! `shop-highlands.js`, `shop-phuclong.js`, `shop-mixue.js`, `shop-tgdd.js`, `shop-dmx.js`,
//! `shop-katinat.js`, `shop-longchau.js`, `shop-paint.js`).

use crate::audio::{SfxEngine, SfxKind};
use crate::backdrops::{BackdropAssets, BackdropEntity};
use crate::camera::FirstPersonController;
use crate::chibi_props::PropKind;
use crate::life::OfficeLifeState;
use crate::lights::LightingState;
use crate::palette::{WorldEntity, srgb_hex};
use crate::quality::EffectiveQuality;
use crate::street::city_grid::{SHOP_CEIL, SHOP_W, ShopDir, ShopFront, shop_depth};
use crate::street::scenes_b::StreetClockOverride;
use crate::street::{GY, StreetMeshBuilder, spawn_backdrop_uv_quad};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use chrono::{Datelike, Local, Weekday};
use station_canvas2d::street_surfaces::draw_lamp_pool_tex;
use station_canvas2d::vn_shop_brands::{
    RegionalEateryKind, VnShopBrand, brand_cell_rects, draw_brand_pack, draw_distant_eatery_sign,
    draw_painted_chain_front,
};
use station_canvas2d::{BrandRegistry, FontEngine};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Exact Oracle `shops.js:99` opening hours predicate mapped to `VnShopBrand`.
pub fn is_shop_open(brand: VnShopBrand, hour_float: f32) -> bool {
    let h = hour_float.rem_euclid(24.0);
    match brand.hours_range() {
        None => true,
        Some((open, close)) => h >= open && h < close,
    }
}

fn brand_opens_at(chain: &str) -> (&'static str, bool) {
    match VnShopBrand::from_chain_id(chain) {
        Some(b) if b.is_24h() => ("24/7", false),
        Some(VnShopBrand::BachHoaXanh) => ("06:30", true),
        Some(VnShopBrand::Mixue) => ("09:00", true),
        Some(VnShopBrand::Tgdd | VnShopBrand::DienMayXanh) => ("08:00", true),
        Some(
            VnShopBrand::CongCaPhe
            | VnShopBrand::Highlands
            | VnShopBrand::PhucLong
            | VnShopBrand::Katinat,
        ) => ("07:00", true),
        Some(VnShopBrand::WinMartPlus | VnShopBrand::LongChau) => ("06:00", true),
        _ => ("06:00", true),
    }
}

/// Walkable ground-floor room, open doorway cutout & interior fixture blockers for a walk-in shop.
#[derive(Debug, Clone)]
pub struct WalkInRoomBounds {
    pub chain: &'static str,
    pub shop_name: &'static str,
    pub closed_at_night: bool,
    pub opens_at: &'static str,
    pub door_pos: Vec2,
    pub room_min: Vec2,
    pub room_max: Vec2,
    pub door_min: Vec2,
    pub door_max: Vec2,
    pub fixtures: Vec<[f32; 4]>,
}

impl WalkInRoomBounds {
    pub fn contains_walkable(&self, x: f32, z: f32) -> bool {
        let in_door = x >= self.door_min.x
            && x <= self.door_max.x
            && z >= self.door_min.y
            && z <= self.door_max.y;
        if in_door {
            return true;
        }
        let in_room = x >= self.room_min.x
            && x <= self.room_max.x
            && z >= self.room_min.y
            && z <= self.room_max.y;
        if !in_room {
            return false;
        }
        !self
            .fixtures
            .iter()
            .any(|&[x0, x1, z0, z1]| x > x0 && x < x1 && z > z0 && z < z1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShopSpotKind {
    Take {
        item_id: &'static str,
        price_k: u32,
        carry: PropKind,
    },
    Pay {
        default_item_id: &'static str,
        default_price_k: u32,
        default_carry: PropKind,
    },
    Sit {
        seat_yaw: f32,
        is_stool: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct StreetShopSpot {
    pub chain: &'static str,
    pub shop_name: &'static str,
    pub closed_at_night: bool,
    pub opens_at: &'static str,
    pub pos: Vec2,
    pub kind: ShopSpotKind,
}

fn chain_catalog(
    chain: &str,
) -> (
    &'static str,
    (&'static str, u32, PropKind),
    (&'static str, u32, PropKind),
    bool,
) {
    match chain {
        "cong" => (
            "Cộng Cà Phê",
            ("cotDuaCaPhe", 59, PropKind::Coffee),
            ("suaChuaCaPhe", 55, PropKind::Coffee),
            true,
        ),
        "highlands" => (
            "Highlands Coffee",
            ("phinSuaDa", 29, PropKind::Coffee),
            ("freezeTraXanh", 55, PropKind::Boba),
            true,
        ),
        "phuclong" => (
            "Phúc Long",
            ("traSuaPhucLong", 55, PropKind::Boba),
            ("traDao", 60, PropKind::Cup),
            true,
        ),
        "mixue" => (
            "Mixue",
            ("cone", 10, PropKind::IceCream),
            ("bubbleTea", 25, PropKind::Boba),
            true,
        ),
        "tgdd" => (
            "Thế Giới Di Động",
            ("phoneCase", 99, PropKind::CarrierBag),
            ("charger", 149, PropKind::CarrierBag),
            true,
        ),
        "dmx" => (
            "Điện Máy Xanh",
            ("kettle", 199, PropKind::CarrierBag),
            ("batteries", 25, PropKind::CarrierBag),
            true,
        ),
        "katinat" => (
            "Katinat",
            ("oolongNuong", 42, PropKind::Boba),
            ("boGiaDuaNon", 55, PropKind::Boba),
            true,
        ),
        "longchau" => (
            "Long Châu",
            ("panadol", 18, PropKind::CarrierBag),
            ("hapacol", 8, PropKind::CarrierBag),
            false,
        ),
        "bhx" => (
            "Bách Hóa Xanh",
            ("eggs", 30, PropKind::GroceryBag),
            ("meat", 65, PropKind::GroceryBag),
            false,
        ),
        "winmart" => (
            "WinMart+",
            ("milk", 32, PropKind::GroceryBag),
            ("veg", 12, PropKind::GroceryBag),
            false,
        ),
        "gs25" => (
            "GS25",
            ("bananaMilk", 28, PropKind::Cup),
            ("tok", 35, PropKind::Tokbokki),
            true,
        ),
        "seven" => (
            "7-Eleven",
            ("onigiri", 17, PropKind::Onigiri),
            ("bun", 19, PropKind::BanhBao),
            true,
        ),
        "ministop" => (
            "Ministop",
            ("softServe", 10, PropKind::IceCream),
            ("friedChicken", 25, PropKind::Chicken),
            true,
        ),
        _ => (
            "Circle K",
            ("peachTea", 20, PropKind::Cup),
            ("noodle", 12, PropKind::Noodle),
            true,
        ),
    }
}

fn local_aabb_to_world(f: &ShopFrame, x0: f32, x1: f32, z0: f32, z1: f32) -> [f32; 4] {
    let a = f.pt(x0, 0.0, z0);
    let b = f.pt(x1, 0.0, z1);
    [a.x.min(b.x), a.x.max(b.x), a.z.min(b.z), a.z.max(b.z)]
}

fn chain_fixture_bounds(f: &ShopFrame, chain: &str, depth: f32) -> Vec<[f32; 4]> {
    match chain {
        "cong" | "highlands" | "phuclong" | "katinat" | "mixue" => vec![
            local_aabb_to_world(f, -2.9, 0.5, -depth + 0.5, -depth + 1.55),
            local_aabb_to_world(f, 1.0, 2.85, -2.15, -1.15),
        ],
        "tgdd" => vec![
            local_aabb_to_world(f, -2.45, -0.65, -2.25, -1.45),
            local_aabb_to_world(f, 0.65, 2.45, -2.25, -1.45),
            local_aabb_to_world(f, -1.35, 1.35, -depth + 0.45, -depth + 1.25),
        ],
        "dmx" => vec![
            local_aabb_to_world(f, -1.45, 0.65, -2.55, -1.25),
            local_aabb_to_world(f, -2.02, 0.62, -depth + 0.55, -depth + 1.15),
            local_aabb_to_world(f, 1.55, 3.05, -2.95, -2.25),
        ],
        "longchau" => vec![local_aabb_to_world(f, -2.45, 2.45, -depth + 0.95, -depth + 1.75)],
        _ => vec![
            local_aabb_to_world(f, -1.00, -0.30, -3.05, -0.85),
            local_aabb_to_world(f, 0.25, 0.95, -3.05, -0.85),
            local_aabb_to_world(f, 1.80, 2.65, -2.95, -0.75),
        ],
    }
}

/// Builds exact walkable room cutouts, fixture blockers, and Take/Pay/Sit spots for all walk-in shops.
pub fn build_shop_nav_zones_and_spots(
    shop_fronts: &[ShopFront],
    city: &str,
) -> (Vec<WalkInRoomBounds>, Vec<StreetShopSpot>) {
    let (set, walk_in_count) = city_shop_set(city);
    let mut rooms = Vec::new();
    let mut spots = Vec::new();

    for (idx, front) in shop_fronts.iter().enumerate() {
        if idx >= walk_in_count || idx >= set.len() {
            break;
        }
        let chain = set[idx];
        let f = ShopFrame::from_front(front);
        let depth = shop_depth(front.deep);
        let hw = SHOP_W * 0.5 - 0.35;

        let p_a = f.pt(-hw, 0.0, -depth + 0.45);
        let p_b = f.pt(hw, 0.0, -0.15);
        let room_min = Vec2::new(p_a.x.min(p_b.x), p_a.z.min(p_b.z));
        let room_max = Vec2::new(p_a.x.max(p_b.x), p_a.z.max(p_b.z));

        let d_a = f.pt(-DOOR_HALF, 0.0, -0.65);
        let d_b = f.pt(DOOR_HALF, 0.0, 0.85);
        let door_min = Vec2::new(d_a.x.min(d_b.x), d_a.z.min(d_b.z));
        let door_max = Vec2::new(d_a.x.max(d_b.x), d_a.z.max(d_b.z));

        let (shop_name, item_a, item_b, has_seats) = chain_catalog(chain);
        let (opens_at, closed_at_night) = brand_opens_at(chain);
        let door_w = f.pt(0.0, 0.0, 0.65);
        let fixtures = chain_fixture_bounds(&f, chain, depth);

        rooms.push(WalkInRoomBounds {
            chain,
            shop_name,
            closed_at_night,
            opens_at,
            door_pos: Vec2::new(door_w.x, door_w.z),
            room_min,
            room_max,
            door_min,
            door_max,
            fixtures,
        });

        let take_w = f.pt(0.65, 0.0, -depth * 0.62);
        spots.push(StreetShopSpot {
            chain,
            shop_name,
            closed_at_night,
            opens_at,
            pos: Vec2::new(take_w.x, take_w.z),
            kind: ShopSpotKind::Take {
                item_id: item_a.0,
                price_k: item_a.1,
                carry: item_a.2,
            },
        });
        let pay_w = f.pt(-1.15, 0.0, -depth * 0.55);
        spots.push(StreetShopSpot {
            chain,
            shop_name,
            closed_at_night,
            opens_at,
            pos: Vec2::new(pay_w.x, pay_w.z),
            kind: ShopSpotKind::Pay {
                default_item_id: item_b.0,
                default_price_k: item_b.1,
                default_carry: item_b.2,
            },
        });
        if has_seats {
            let sit_w = f.pt(1.65, 0.0, -1.25);
            spots.push(StreetShopSpot {
                chain,
                shop_name,
                closed_at_night,
                opens_at,
                pos: Vec2::new(sit_w.x, sit_w.z),
                kind: ShopSpotKind::Sit {
                    seat_yaw: f.yaw,
                    is_stool: chain == "cong",
                },
            });
        }
    }

    (rooms, spots)
}

const FL: f32 = 0.12;
const SIGN_H: f32 = 0.86;
const DOOR_HALF: f32 = 0.82;

const SET_HCM: [&str; 12] = ["gs25", "mixue", "bhx", "dmx", "highlands", "tgdd", "cong", "longchau", "phuclong", "katinat", "ministop", "circlek"];
const SET_HN: [&str; 12] = ["circlek", "mixue", "highlands", "cong", "tgdd", "longchau", "phuclong", "katinat", "gs25", "pho", "dmx", "buncha"];
const SET_HP: [&str; 12] = ["winmart", "mixue", "highlands", "tgdd", "longchau", "phuclong", "banhdacua", "circlek", "dmx", "cong", "haisan", "longchau"];
const SET_DN: [&str; 12] = ["winmart", "mixue", "highlands", "tgdd", "longchau", "phuclong", "miquang", "haisan", "dmx", "cong", "banhxeo", "longchau"];
const SET_HUE: [&str; 12] = ["winmart", "mixue", "highlands", "tgdd", "longchau", "bunbo", "comhen", "dmx", "winmart", "banhxeo", "longchau", "cong"];
const SET_NT: [&str; 12] = ["winmart", "mixue", "highlands", "tgdd", "longchau", "phuclong", "bunchaca", "haisan", "dmx", "cong", "banhxeo", "longchau"];
const SET_DL: [&str; 12] = ["winmart", "mixue", "highlands", "tgdd", "longchau", "phuclong", "katinat", "banhcan", "suadau", "dmx", "cong", "banhxeo"];
const SET_CT: [&str; 12] = ["bhx", "mixue", "highlands", "tgdd", "longchau", "phuclong", "katinat", "winmart", "hutieu", "laumam", "dmx", "bhx"];

#[derive(Component)]
pub struct WalkInShopRoom {
    pub chain: &'static str,
    pub doorway: Vec3,
    pub dir_out: Vec3,
}

#[derive(Component)]
pub struct MixueSnowKing {
    pub base_y: f32,
    pub base_yaw: f32,
}

#[derive(Component)]
pub struct TgddTubeDancer {
    pub base_pos: Vec3,
    pub base_rot: Quat,
    pub seg_idx: usize,
}

#[derive(Component)]
pub struct TgddTubeArm {
    pub base_pos: Vec3,
    pub base_rot: Quat,
    pub side: f32,
}

#[derive(Component)]
pub struct DmxBlueDancer {
    pub base_pos: Vec3,
    pub base_rot: Quat,
}

#[derive(Component)]
pub struct DmxStandFan {
    pub base_rot: Quat,
    pub idx: usize,
}

#[derive(Component)]
pub struct ShopNightShutter {
    pub brand: VnShopBrand,
    pub open_y: f32,
    pub closed_y: f32,
    pub roll: f32,
}

#[derive(Component)]
pub struct ShopSlidingDoor {
    pub base_center: Vec3,
    pub rot: Quat,
    pub side: f32,
    pub half_span: f32,
    pub open_t: f32,
    pub brand: VnShopBrand,
}

#[derive(Component)]
pub struct ShopFolk {
    pub base_pos: Vec3,
    pub yaw: f32,
    pub phase: f32,
    pub role: u8,
    pub brand: VnShopBrand,
    pub seated: bool,
}

/// Marker on shop fascia quads so Day↔Night toggling updates lightbox emissive live.
/// Warm additive pavement light pool spilling out of open walk-in shops at night (`shops.js:555, 822`).
#[derive(Component)]
pub struct CityNightShopPool {
    pub brand: VnShopBrand,
}

#[derive(Component)]
pub struct ShopLightboxNight;

/// Marker on counter front logo panel decals (`rects.panel`).
#[derive(Component)]
pub struct ShopPanelDecal;

/// Marker on per-brand bespoke extra decals (`rects.extra`: badges, A-frames, blade signs, QR stands).
#[derive(Component)]
pub struct ShopExtraDecal;

/// Dry afternoon (`14:00–20:00`) mother+child sharing soft-serve outside Ministop.
#[derive(Component)]
pub struct MinistopSoftServePair;

/// Marker on illuminated interior backing panels synced with `is_shop_open` (`0.65` open vs `0.04` closed).
#[derive(Component)]
pub struct ShopInteriorGlow {
    pub brand: VnShopBrand,
}

/// Returns `(chain_roster, walk_in_count)` matching `shops.js:52,70-79` (`hcm` = 11 walk-ins incl. restored `Ministop`).
pub fn city_shop_set(city: &str) -> (&'static [&'static str; 12], usize) {
    match city.to_ascii_lowercase().as_str() {
        "hn" => (&SET_HN, 8),
        "hp" => (&SET_HP, 8),
        "dn" => (&SET_DN, 8),
        "hue" => (&SET_HUE, 8),
        "nt" => (&SET_NT, 8),
        "dl" => (&SET_DL, 8),
        "ct" => (&SET_CT, 8),
        _ => (&SET_HCM, 11),
    }
}

pub struct ShopFrame {
    pub origin: Vec3,
    pub rot: Quat,
    pub yaw: f32,
    pub dir_out: Vec3,
}

impl ShopFrame {
    pub fn from_front(front: &ShopFront) -> Self {
        let (yaw, dir_out) = match front.dir {
            ShopDir::PosX => (FRAC_PI_2, Vec3::X),
            ShopDir::PosZ => (0.0, Vec3::Z),
        };
        Self {
            origin: Vec3::new(front.x, GY, front.z),
            rot: Quat::from_rotation_y(yaw),
            yaw,
            dir_out,
        }
    }

    pub fn pt(&self, lx: f32, ly: f32, lz: f32) -> Vec3 {
        self.origin + self.rot * Vec3::new(lx, ly, lz)
    }
}

fn push_shop_box(b: &mut StreetMeshBuilder, f: &ShopFrame, lx: f32, ly: f32, lz: f32, w: f32, h: f32, d: f32, hex: &str) {
    b.push_box_rot(f.pt(lx, ly, lz), Vec3::new(w, h, d), f.rot, hex);
}

fn push_shop_cyl(b: &mut StreetMeshBuilder, f: &ShopFrame, lx: f32, ly: f32, lz: f32, r0: f32, r1: f32, h: f32, hex: &str) {
    b.push_cyl_rot(f.pt(lx, ly, lz), r0, r1, h, 10, f.rot, hex);
}

fn push_kerb_scooter(b: &mut StreetMeshBuilder, f: &ShopFrame, lx: f32, lz: f32, yaw_off: f32, paint: &str) {
    let pos = f.pt(lx, FL, lz);
    let rot = f.rot * Quat::from_rotation_y(yaw_off);
    b.push_box_rot(pos + rot * Vec3::new(-0.22, 0.56, 0.0), Vec3::new(0.90, 0.30, 0.32), rot, paint);
    b.push_box_rot(pos + rot * Vec3::new(0.42, 0.74, 0.0), Vec3::new(0.18, 0.58, 0.36), rot, paint);
    b.push_box_rot(pos + rot * Vec3::new(-0.20, 0.76, 0.0), Vec3::new(0.66, 0.10, 0.28), rot, "#1C1E22");
    for x in [-0.48_f32, 0.48] {
        b.push_cyl_rot(
            pos + rot * Vec3::new(x, 0.24, 0.0),
            0.24,
            0.24,
            0.09,
            10,
            rot * Quat::from_rotation_x(FRAC_PI_2),
            "#16181C",
        );
    }
}

/// Community Cà Phê vintage olive-green bicycle (`shop-cong.js:272-281`): 2 16-segment hollow torus
/// wheel rings, 7 green frame tubes, handlebar, leather saddle, and front rattan flower basket.
pub fn spawn_cong_vintage_bicycle(solid: &mut StreetMeshBuilder, f: &ShopFrame) {
    let bx = -2.55_f32;
    let bz = 1.08_f32;
    for wx in [-0.52_f32, 0.52] {
        let rim_segs = 16usize;
        let wheel_r = 0.30_f32;
        for i in 0..rim_segs {
            let a0 = (i as f32 / rim_segs as f32) * TAU;
            let a1 = ((i + 1) as f32 / rim_segs as f32) * TAU;
            let p0 = f.pt(bx + wx + a0.cos() * wheel_r, FL + 0.31 + a0.sin() * wheel_r, bz);
            let p1 = f.pt(bx + wx + a1.cos() * wheel_r, FL + 0.31 + a1.sin() * wheel_r, bz);
            solid.push_bar(p0, p1, 0.018, 6, "#1E1E1E");
        }
        push_shop_cyl(solid, f, bx + wx, FL + 0.31, bz, 0.04, 0.04, 0.06, "#9AA2AD");
    }
    let frame_tubes: [(f32, f32, f32, f32); 7] = [
        (-0.52, 0.31, -0.05, 0.62),
        (-0.05, 0.62, 0.44, 0.62),
        (-0.05, 0.62, 0.0, 0.31),
        (0.0, 0.31, -0.52, 0.31),
        (0.44, 0.62, 0.52, 0.31),
        (0.44, 0.62, 0.40, 0.86),
        (-0.05, 0.62, -0.10, 0.80),
    ];
    for (x0, y0, x1, y1) in frame_tubes {
        solid.push_bar(
            f.pt(bx + x0, FL + y0, bz),
            f.pt(bx + x1, FL + y1, bz),
            0.016,
            6,
            "#1F4E3A",
        );
    }
    push_shop_box(solid, f, bx + 0.40, FL + 0.87, bz, 0.04, 0.03, 0.42, "#2B2F36");
    push_shop_box(solid, f, bx - 0.10, FL + 0.82, bz, 0.20, 0.04, 0.12, "#3A2A20");
    push_shop_box(solid, f, bx + 0.66, FL + 0.82, bz, 0.26, 0.16, 0.24, "#B8955A");
    for (dx, dz, fc) in [
        (0.60, -0.05, "#E8597A"),
        (0.70, 0.05, "#F2C230"),
        (0.68, -0.08, "#F4F2EC"),
        (0.62, 0.07, "#E8597A"),
    ] {
        solid.push_sphere(f.pt(bx + dx, FL + 0.94, bz + dz), Vec3::splat(0.055), fc);
    }
}

/// Spawns Thế Giới Di Động's blower + 6 hinged yellow/black tube dancer segments + 2 arms (`shop-tgdd.js:145-171`).
pub fn spawn_tgdd_air_dancer(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    f: &ShopFrame,
    open_now: bool,
    rain: f32,
) {
    let blower = f.pt(-3.05, FL, 1.15);
    let mut base_b = StreetMeshBuilder::default();
    base_b.push_box_rot(blower + Vec3::new(0.0, 0.16, 0.0), Vec3::new(0.46, 0.32, 0.46), f.rot, "#141414");
    base_b.push_box_rot(blower + Vec3::new(0.0, 0.33, 0.0), Vec3::new(0.40, 0.02, 0.40), f.rot, "#3A3F47");
    let base_mesh = ba.add_mesh(meshes, base_b.build());
    let base_mat = ba.mat(materials, "#FFFFFF", 0.72, 0.10);
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        Mesh3d(base_mesh),
        MeshMaterial3d(base_mat),
        Transform::IDENTITY,
    ));

    let seg_h = 0.34_f32;
    let body_mat = ba.mat(materials, "#FFFFFF", 0.75, 0.0);
    let active = open_now && rain < 0.05;
    let vis = if active { Visibility::Inherited } else { Visibility::Hidden };

    for seg_idx in 0..6usize {
        let col = if seg_idx == 2 || seg_idx == 4 { "#141414" } else { "#FFD400" };
        let mut sb = StreetMeshBuilder::default();
        sb.push_cyl(Vec3::new(0.0, seg_h * 0.5, 0.0), 0.15, 0.17, seg_h, 12, col);
        if seg_idx == 5 {
            sb.push_sphere(Vec3::new(0.0, seg_h, 0.0), Vec3::new(0.16, 0.13, 0.16), "#FFD400");
            for sx in [-0.06_f32, 0.06] {
                sb.push_sphere(Vec3::new(sx, seg_h * 0.62, 0.13), Vec3::splat(0.048), "#FFFFFF");
                sb.push_sphere(Vec3::new(sx, seg_h * 0.62, 0.17), Vec3::splat(0.024), "#141414");
            }
            sb.push_box(Vec3::new(0.0, seg_h * 0.32, 0.155), Vec3::new(0.12, 0.025, 0.02), "#D32F2F");
            for i in 0..5 {
                let bx = (i as f32 - 2.0) * 0.04;
                sb.push_cyl(Vec3::new(bx, seg_h + 0.15, 0.0), 0.005, 0.028, 0.14, 5, "#141414");
            }
        }
        let seg_mesh = ba.add_mesh(meshes, sb.build());
        let seg_pos = blower + Vec3::new(0.0, 0.34 + seg_idx as f32 * seg_h, 0.0);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            TgddTubeDancer {
                base_pos: blower + Vec3::new(0.0, 0.34, 0.0),
                base_rot: f.rot,
                seg_idx,
            },
            Mesh3d(seg_mesh),
            MeshMaterial3d(body_mat.clone()),
            Transform::from_translation(seg_pos).with_rotation(f.rot),
            vis,
        ));
    }

    for side in [-1.0_f32, 1.0] {
        let mut ab = StreetMeshBuilder::default();
        ab.push_bar(Vec3::ZERO, Vec3::new(side * 0.48, 0.42, 0.04), 0.055, 8, "#FFD400");
        let amesh = ba.add_mesh(meshes, ab.build());
        let apos = blower + Vec3::new(0.0, 0.34 + 4.0 * seg_h + 0.22, 0.0);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            TgddTubeArm {
                base_pos: apos,
                base_rot: f.rot,
                side,
            },
            Mesh3d(amesh),
            MeshMaterial3d(body_mat.clone()),
            Transform::from_translation(apos).with_rotation(f.rot),
            vis,
        ));
    }
}

/// Spawns Điện Máy Xanh's `"người xanh"` door dancer, 3 spinning stand fans & 6 illustrated TV screens (`shop-dmx.js`).
#[allow(clippy::too_many_arguments)]
pub fn spawn_dmx_blue_dancer_and_appliances(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    f: &ShopFrame,
    shop_mat: &Handle<StandardMaterial>,
    depth: f32,
    open_now: bool,
    rain: f32,
) {
    let dancer_pos = f.pt(2.65, FL, 1.15);
    let mut db = StreetMeshBuilder::default();
    db.push_box(Vec3::new(0.0, 0.90 + 0.28, 0.0), Vec3::new(0.36, 0.56, 0.22), "#1EA8E8");
    db.push_cyl_rot(
        Vec3::new(0.0, 1.24, 0.112),
        0.10,
        0.10,
        0.015,
        14,
        Quat::from_rotation_x(FRAC_PI_2),
        "#FFF200",
    );
    db.push_sphere(Vec3::new(0.0, 1.63, 0.0), Vec3::new(0.14, 0.15, 0.14), "#1EA8E8");
    for sx in [-0.10_f32, 0.10] {
        db.push_bar(Vec3::new(sx, 0.90, 0.0), Vec3::new(sx, 0.04, 0.0), 0.07, 6, "#1EA8E8");
    }
    for sx in [-0.24_f32, 0.24] {
        db.push_bar(Vec3::new(sx, 1.42, 0.0), Vec3::new(sx * 1.45, 1.88, 0.06), 0.05, 6, "#1EA8E8");
    }
    let dmesh = ba.add_mesh(meshes, db.build());
    let dmat = ba.mat(materials, "#FFFFFF", 0.55, 0.0);
    let d_vis = if open_now && rain < 0.05 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        DmxBlueDancer {
            base_pos: dancer_pos,
            base_rot: f.rot,
        },
        Mesh3d(dmesh),
        MeshMaterial3d(dmat),
        Transform::from_translation(dancer_pos).with_rotation(f.rot),
        d_vis,
    ));

    // 3 spinning stand fan rotors
    let mut rotor_b = StreetMeshBuilder::default();
    rotor_b.push_cyl_rot(
        Vec3::ZERO,
        0.035,
        0.035,
        0.04,
        8,
        Quat::from_rotation_z(FRAC_PI_2),
        "#C9CED6",
    );
    for k in 0..3 {
        let a = (k as f32 / 3.0) * TAU;
        rotor_b.push_box_rot(
            Vec3::new(0.0, a.cos() * 0.10, a.sin() * 0.10),
            Vec3::new(0.015, 0.15, 0.05),
            Quat::from_rotation_x(a),
            "#BFE3F5",
        );
    }
    let rotor_mesh = ba.add_mesh(meshes, rotor_b.build());
    let rotor_mat = ba.mat(materials, "#FFFFFF", 0.40, 0.1);
    for (idx, z) in [-0.5_f32, -1.0, -1.5].iter().enumerate() {
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            DmxStandFan { base_rot: f.rot, idx },
            Mesh3d(rotor_mesh.clone()),
            MeshMaterial3d(rotor_mat.clone()),
            Transform::from_translation(f.pt(2.94, FL + 1.08, *z)).with_rotation(f.rot),
        ));
    }

    // 6 UV-cropped illuminated TV screens on back wall
    let tv_pos = [
        (-2.15_f32, 1.70_f32),
        (-0.85, 1.70),
        (0.45, 1.70),
        (-2.15, 0.93),
        (-0.85, 0.93),
        (0.45, 0.93),
    ];
    for (k, (tx, ty)) in tv_pos.iter().enumerate() {
        let sx = 823.0 + (k % 2) as f32 * 102.0;
        let sy = 213.0 + (k / 2) as f32 * 60.0;
        spawn_backdrop_uv_quad(
            commands,
            meshes,
            ba,
            shop_mat.clone(),
            1024.0,
            512.0,
            [sx, sy, 96.0, 54.0],
            f.pt(*tx, FL + *ty, -depth + 0.19),
            Vec2::new(1.16, 0.65),
            f.rot,
        );
    }
}

fn build_chain_interior(solid: &mut StreetMeshBuilder, f: &ShopFrame, chain: &str, depth: f32) {
    let (floor_col, wall_col, counter_col, accent_col) = match chain {
        "cong" => ("#8A6848", "#56663A", "#5A3C24", "#C8202A"),
        "highlands" => ("#8A5A3B", "#EFE6D8", "#7A4B2E", "#9B1C21"),
        "phuclong" => ("#D4C4AE", "#F4F2EC", "#A47A52", "#006F3C"),
        "mixue" => ("#F1ECE7", "#FFFFFF", "#E50914", "#F6C343"),
        "tgdd" => ("#E9ECF0", "#F7F8FA", "#141414", "#FFD400"),
        "dmx" => ("#E6ECF2", "#F4F8FC", "#00AEEF", "#FFF200"),
        "katinat" => ("#E7DFD3", "#F1ECE4", "#1A2B4C", "#BF9369"),
        "longchau" => ("#EEF1F4", "#F5F7FA", "#1554D1", "#51B848"),
        "bhx" => ("#DFE5E0", "#F2F6F2", "#008C44", "#FFE600"),
        "winmart" => ("#EAE6E0", "#F7F5F2", "#E21B2A", "#FFFFFF"),
        "gs25" => ("#E8EDF2", "#F7F9FB", "#0068B7", "#2BB8E6"),
        "ministop" => ("#E9EFF7", "#F7F9FC", "#003894", "#FFD200"),
        _ => ("#ECEBE8", "#F7F6F4", "#E21F26", "#F39C1F"),
    };

    let hw = SHOP_W * 0.5;
    push_shop_box(solid, f, 0.0, FL * 0.5, -depth * 0.5, SHOP_W, FL, depth, floor_col);
    push_shop_box(solid, f, 0.0, SHOP_CEIL - 0.04, -depth * 0.5, SHOP_W, 0.08, depth, "#F3F2EE");
    push_shop_box(solid, f, 0.0, SHOP_CEIL * 0.5, -depth + 0.06, SHOP_W, SHOP_CEIL, 0.12, wall_col);
    push_shop_box(solid, f, -hw + 0.06, SHOP_CEIL * 0.5, -depth * 0.5, 0.12, SHOP_CEIL, depth, wall_col);
    push_shop_box(solid, f, hw - 0.06, SHOP_CEIL * 0.5, -depth * 0.5, 0.12, SHOP_CEIL, depth, wall_col);

    let frame_col = if chain == "cong" { "#3F4B2A" } else { "#4A515B" };
    for mx in [-hw + 0.06, -DOOR_HALF, DOOR_HALF, hw - 0.06] {
        push_shop_box(solid, f, mx, FL + 1.15, -0.04, 0.08, 2.30, 0.08, frame_col);
    }
    push_shop_box(solid, f, 0.0, FL + 2.32, -0.04, SHOP_W, 0.08, 0.08, frame_col);

    match chain {
        "cong" => {
            for k in 0..10 {
                push_shop_box(
                    solid,
                    f,
                    -3.16 + k as f32 * 0.245,
                    FL + 2.25,
                    0.42,
                    0.24,
                    0.05,
                    0.80,
                    if k % 2 == 1 { "#B5562E" } else { "#A54C27" },
                );
            }
            push_shop_box(solid, f, -1.35, FL + 0.48, -depth + 1.15, 2.5, 0.96, 0.65, counter_col);
            push_shop_cyl(solid, f, -1.9, FL + 1.12, -depth + 1.1, 0.07, 0.07, 0.28, "#C8202A");
            push_shop_cyl(solid, f, -1.65, FL + 1.10, -depth + 1.1, 0.06, 0.06, 0.24, "#3A7A42");
            push_shop_box(solid, f, 1.55, FL + 0.24, -depth + 0.55, 2.6, 0.48, 0.56, "#6B462B");
            for k in 0..4 {
                push_shop_box(solid, f, 0.60 + k as f32 * 0.62, FL + 0.56, -depth + 0.42, 0.44, 0.34, 0.14, "#C8202A");
                push_shop_box(solid, f, 0.60 + k as f32 * 0.62, FL + 0.58, -depth + 0.495, 0.16, 0.16, 0.02, "#F2C230");
            }
            push_shop_box(solid, f, 2.75, FL + 0.72, -depth + 0.75, 0.58, 0.48, 0.42, "#5E3C24");
            push_shop_box(solid, f, 2.75, FL + 0.74, -depth + 0.97, 0.40, 0.32, 0.03, "#2A343B");
            for tx in [1.1_f32, 2.2] {
                push_shop_box(solid, f, tx, FL + 0.38, -1.55, 0.72, 0.05, 0.52, "#7A5232");
                push_shop_box(solid, f, tx - 0.30, FL + 0.19, -1.55, 0.06, 0.38, 0.46, "#4E3422");
                push_shop_box(solid, f, tx + 0.30, FL + 0.19, -1.55, 0.06, 0.38, 0.46, "#4E3422");
            }
            for tx in [-2.55_f32, -1.45] {
                push_shop_box(solid, f, tx, FL + 0.48, 0.62, 0.50, 0.03, 0.40, "#9C7048");
                push_shop_box(solid, f, tx, FL + 0.24, 0.62, 0.04, 0.47, 0.32, "#4E3422");
                // Sidewalk low wooden stools flanking Cộng outdoor tables
                for sx in [-0.36_f32, 0.36] {
                    push_shop_box(solid, f, tx + sx, FL + 0.17, 0.62, 0.24, 0.34, 0.24, "#5E3F26");
                }
            }
            spawn_cong_vintage_bicycle(solid, f);
        }
        "highlands" => {
            push_shop_box(solid, f, -1.8, FL + 1.35, -depth + 0.12, 3.0, 2.50, 0.04, "#9B1C21");
            push_shop_box(solid, f, -1.1, FL + 0.48, -depth + 1.15, 3.2, 0.96, 0.68, "#7A4B2E");
            push_shop_box(solid, f, -1.1, FL + 0.98, -depth + 1.15, 3.26, 0.05, 0.72, "#2A2421");
            push_shop_box(solid, f, -2.1, FL + 1.18, -depth + 1.10, 0.76, 0.44, 0.44, "#C9CED6");
            push_shop_box(solid, f, -2.1, FL + 1.43, -depth + 1.10, 0.76, 0.06, 0.44, "#9B1C21");
            for k in 0..8 {
                push_shop_cyl(solid, f, -1.3 + k as f32 * 0.13, FL + 1.04, -depth + 1.12, 0.035, 0.03, 0.08, "#B8BDC4");
            }
            push_shop_box(solid, f, 0.05, FL + 1.16, -depth + 1.12, 0.68, 0.36, 0.44, "#DCEBF2");
            for tx in [1.45_f32, 2.45] {
                push_shop_cyl(solid, f, tx, FL + 0.72, -1.65, 0.36, 0.36, 0.05, "#7A4B2E");
                push_shop_cyl(solid, f, tx, FL + 0.36, -1.65, 0.04, 0.16, 0.72, "#2A2421");
            }
            push_shop_cyl(solid, f, 2.1, FL + 0.70, 0.75, 0.35, 0.35, 0.05, "#7A4B2E");
            push_shop_cyl(solid, f, 2.1, FL + 0.35, 0.75, 0.04, 0.14, 0.70, "#2B2F36");
        }
        "phuclong" => {
            push_shop_box(solid, f, -1.1, FL + 0.48, -depth + 1.15, 3.2, 0.96, 0.68, "#A47A52");
            push_shop_box(solid, f, -1.1, FL + 0.50, -depth + 1.50, 3.1, 0.34, 0.04, "#006F3C");
            for row in 0..3 {
                push_shop_box(solid, f, -1.1, FL + 0.85 + row as f32 * 0.46, -depth + 0.28, 3.0, 0.05, 0.30, "#6E4A2E");
                for k in 0..6 {
                    push_shop_cyl(solid, f, -2.3 + k as f32 * 0.46, FL + 1.00 + row as f32 * 0.46, -depth + 0.28, 0.07, 0.07, 0.22, if k % 2 == 0 { "#006F3C" } else { "#C9A04B" });
                }
            }
            push_shop_box(solid, f, 1.9, FL + 0.72, -1.65, 1.65, 0.06, 0.82, "#6E4A2E");
            for lx in [1.2_f32, 2.6] {
                push_shop_box(solid, f, lx, FL + 0.36, -1.65, 0.08, 0.72, 0.68, "#4E3422");
            }
        }
        "katinat" => {
            push_shop_box(solid, f, -1.1, FL + 0.48, -depth + 1.15, 3.2, 0.96, 0.68, "#1A2B4C");
            push_shop_box(solid, f, -1.1, FL + 0.98, -depth + 1.15, 3.26, 0.05, 0.72, "#E4D9C8");
            for k in 0..5 {
                solid.push_sphere(f.pt(-2.2 + k as f32 * 1.1, SHOP_CEIL - 0.55, -1.45), Vec3::splat(0.14), "#FFE2A8");
            }
            for tx in [1.5_f32, 2.45] {
                push_shop_cyl(solid, f, tx, FL + 0.72, -1.65, 0.34, 0.34, 0.05, "#9A7552");
                push_shop_cyl(solid, f, tx, FL + 0.36, -1.65, 0.04, 0.14, 0.72, "#1A2B4C");
            }
        }
        "mixue" => {
            push_shop_box(solid, f, -0.95, FL + 0.48, -depth + 1.25, 3.4, 0.96, 0.72, "#E50914");
            push_shop_box(solid, f, -0.95, FL + 0.98, -depth + 1.25, 3.46, 0.05, 0.76, "#FFFFFF");
            push_shop_box(solid, f, -2.0, FL + 1.32, -depth + 1.22, 0.56, 0.64, 0.52, "#DCE2E8");
            push_shop_box(solid, f, -2.0, FL + 1.66, -depth + 1.22, 0.56, 0.08, 0.52, "#E50914");
            for tx in [1.6_f32, 2.45] {
                push_shop_box(solid, f, tx, FL + 0.70, -1.7, 0.64, 0.05, 0.64, "#FFFFFF");
                push_shop_cyl(solid, f, tx, FL + 0.35, -1.7, 0.04, 0.14, 0.70, "#B9C0C8");
                push_shop_cyl(solid, f, tx, FL + 0.22, -1.15, 0.16, 0.16, 0.44, "#8A5E3B");
                push_shop_cyl(solid, f, tx, FL + 0.22, -2.25, 0.16, 0.16, 0.44, "#8A5E3B");
            }
        }
        "tgdd" => {
            for tx in [-1.55_f32, 1.55] {
                push_shop_box(solid, f, tx, FL + 0.45, -1.85, 1.75, 0.88, 0.74, "#F7F8FA");
                push_shop_box(solid, f, tx, FL + 0.90, -1.85, 1.78, 0.04, 0.78, "#FFD400");
                for k in 0..4 {
                    let px = tx - 0.60 + k as f32 * 0.40;
                    push_shop_box(solid, f, px, FL + 0.99, -1.68, 0.10, 0.14, 0.04, "#1C232B");
                    push_shop_box(solid, f, px, FL + 0.96, -2.02, 0.10, 0.12, 0.04, "#FFD400");
                }
            }
            push_shop_box(solid, f, 0.0, FL + 0.48, -depth + 0.85, 2.6, 0.96, 0.62, "#141414");
            push_shop_box(solid, f, 0.0, FL + 0.14, -depth + 1.18, 2.6, 0.16, 0.04, "#FFD400");
        }
        "dmx" => {
            let tv_cols = ["#3C8DDE", "#2E8B3E", "#FF2D55", "#00C7BE", "#E8603C", "#00AEEF"];
            for idx in 0..6 {
                let col = idx % 3;
                let row = idx / 3;
                let tx = -2.15 + col as f32 * 1.30;
                let ty = FL + 1.70 - row as f32 * 0.77;
                push_shop_box(solid, f, tx, ty, -depth + 0.15, 1.24, 0.70, 0.06, "#16181C");
                push_shop_box(solid, f, tx, ty, -depth + 0.175, 1.18, 0.65, 0.01, tv_cols[idx]);
            }
            // Kettle/cooker/air-fryer/blender island
            let tz = -depth + 0.85;
            push_shop_box(solid, f, -0.7, FL + 0.75, tz, 2.6, 0.04, 0.55, "#F4F4F2");
            push_shop_box(solid, f, -0.7, FL + 0.365, tz, 2.54, 0.73, 0.50, "#CDD3DA");
            for (k, ax) in [-1.7_f32, -1.0, -0.3, 0.35].iter().enumerate() {
                if k == 0 {
                    push_shop_cyl(solid, f, *ax, FL + 0.86, tz, 0.12, 0.12, 0.17, "#F7F7F5");
                } else if k == 1 {
                    push_shop_cyl(solid, f, *ax, FL + 0.88, tz, 0.065, 0.08, 0.22, "#C9CED6");
                } else {
                    push_shop_box(solid, f, *ax, FL + 0.90, tz, 0.22, 0.25, 0.22, "#1E2125");
                }
            }
            // Washing machine island & left fridges
            push_shop_box(solid, f, -0.4, FL + 0.04, -1.9, 2.05, 0.08, 1.30, "#D6DBE1");
            for wx in [-1.1_f32, -0.4, 0.3] {
                push_shop_box(solid, f, wx, FL + 0.50, -1.60, 0.58, 0.84, 0.58, "#F7F8FA");
                push_shop_cyl(solid, f, wx, FL + 0.45, -1.29, 0.19, 0.19, 0.03, "#2B3440");
            }
            // 3 Stand fans + 4 split ACs on right wall
            for z in [-0.5_f32, -1.0, -1.5] {
                push_shop_cyl(solid, f, 3.0, FL + 0.02, z, 0.17, 0.19, 0.04, "#E6E9ED");
                push_shop_cyl(solid, f, 3.0, FL + 0.52, z, 0.018, 0.018, 1.0, "#D8DCE1");
            }
            for z in [-0.75_f32, -1.7, -2.65, -3.6] {
                if z > -depth + 0.5 {
                    push_shop_box(solid, f, hw - 0.17, FL + 2.12, z, 0.22, 0.28, 0.86, "#F7F8FA");
                    push_shop_box(solid, f, hw - 0.285, FL + 2.02, z, 0.012, 0.045, 0.76, "#5A6270");
                }
            }
            // 2 Massage chairs on left
            for (z, c) in [(-0.78_f32, "#3B2A22"), (-1.60, "#1E1E1E")] {
                push_shop_box(solid, f, -2.35, FL + 0.24, z, 0.92, 0.46, 0.68, c);
                push_shop_box(solid, f, -2.72, FL + 0.76, z, 0.22, 0.78, 0.62, "#C8A951");
            }
        }
        "longchau" => {
            push_shop_box(solid, f, 0.0, FL + 0.48, -depth + 1.35, 4.8, 0.96, 0.64, "#1554D1");
            push_shop_box(solid, f, 0.0, FL + 0.98, -depth + 1.35, 4.86, 0.05, 0.68, "#FFFFFF");
            let box_cols = ["#FFFFFF", "#E8F0FB", "#D9534F", "#2E86DE", "#F39C1F", "#2E9E4A"];
            for row in 0..4 {
                let sy = FL + 0.65 + row as f32 * 0.42;
                push_shop_box(solid, f, 0.0, sy, -depth + 0.26, 5.4, 0.04, 0.28, "#E8ECF2");
                for k in 0..10 {
                    push_shop_box(
                        solid,
                        f,
                        -2.3 + k as f32 * 0.51,
                        sy + 0.13,
                        -depth + 0.28,
                        0.32,
                        0.22,
                        0.18,
                        box_cols[(row * 5 + k) % box_cols.len()],
                    );
                }
            }
            push_shop_box(solid, f, 2.1, FL + 0.42, -1.15, 1.4, 0.08, 0.42, "#1554D1");
        }
        _ => {
            // Stocked 6-bay glass drinks fridges along back wall (`shops.js:370-385`)
            let drinks = ["#E41E2B", "#1C4FA0", "#F7C600", "#2E9E4A", "#F2F2F2", "#0B7FC2", "#FF9F1C", "#46B1E1"];
            let fz = -depth + 0.32;
            push_shop_box(solid, f, 0.0, FL + 1.98, fz, 5.44, 0.14, 0.60, "#CDD3DA");
            push_shop_box(solid, f, 0.0, FL + 0.08, fz, 5.44, 0.16, 0.60, "#CDD3DA");
            for bay in 0..6 {
                let bx = -2.25 + bay as f32 * 0.90;
                push_shop_box(solid, f, bx, FL + 1.04, -depth + 0.10, 0.84, 1.78, 0.03, "#F4F9FF");
                push_shop_box(solid, f, bx - 0.45, FL + 1.02, fz + 0.30, 0.03, 1.94, 0.03, "#5E6670");
                for shelf in 0..5 {
                    let sy = FL + 0.24 + shelf as f32 * 0.35;
                    push_shop_box(solid, f, bx, sy - 0.01, fz + 0.02, 0.82, 0.015, 0.46, "#B8C0C9");
                    for col_i in 0..5 {
                        let px = bx - 0.30 + col_i as f32 * 0.15;
                        push_shop_box(
                            solid,
                            f,
                            px,
                            sy + 0.11,
                            fz + 0.18,
                            0.07,
                            0.20,
                            0.07,
                            drinks[(bay * 3 + shelf * 2 + col_i) % drinks.len()],
                        );
                    }
                }
            }
            let packs = ["#E41E2B", "#1C4FA0", "#F7C600", "#E8742A", "#2E9E4A", "#7E3FA6", "#0B7FC2"];
            for aisle_x in [-1.05_f32, 0.55] {
                push_shop_box(solid, f, aisle_x, FL + 0.72, -1.95, 0.54, 1.42, 2.15, "#E9ECEF");
                for s in 0..3 {
                    for k in 0..4 {
                        push_shop_box(
                            solid,
                            f,
                            aisle_x,
                            FL + 0.35 + s as f32 * 0.40,
                            -1.25 - k as f32 * 0.46,
                            0.58,
                            0.24,
                            0.32,
                            packs[(s * 4 + k + (aisle_x > 0.0) as usize * 3) % packs.len()],
                        );
                    }
                }
            }
            // Convenience store checkout till on right side (`x = +2.2`, `shops.js`)
            let till_x = 2.20_f32;
            push_shop_box(solid, f, till_x, FL + 0.48, -1.85, 0.76, 0.96, 2.20, counter_col);
            push_shop_box(solid, f, till_x, FL + 0.97, -1.85, 0.80, 0.04, 2.24, "#F4F5F7");
            match chain {
                "circlek" => {
                    push_shop_box(solid, f, till_x, FL + 1.05, -1.15, 0.44, 0.12, 0.48, "#C9CED6");
                    push_shop_cyl(solid, f, till_x, FL + 1.13, -1.15, 0.04, 0.04, 0.28, "#C85A32");
                }
                "gs25" => {
                    push_shop_box(solid, f, till_x, FL + 1.05, -1.25, 0.52, 0.16, 0.62, "#C8261B");
                    push_shop_box(solid, f, till_x, FL + 1.15, -1.25, 0.44, 0.04, 0.54, "#E85D2A");
                    // GS25 outdoor blue parasol table + 2 stools
                    push_shop_cyl(solid, f, 2.05, FL + 0.36, 1.05, 0.04, 0.14, 0.72, "#2B2F36");
                    push_shop_cyl(solid, f, 2.05, FL + 0.72, 1.05, 0.42, 0.42, 0.04, "#FFFFFF");
                    push_shop_cyl(solid, f, 2.05, FL + 1.38, 1.05, 0.025, 0.025, 2.10, "#C9CED6");
                    push_shop_cyl(solid, f, 2.05, FL + 2.38, 1.05, 0.08, 0.92, 0.32, "#0068B7");
                    for sx in [-0.52_f32, 0.52] {
                        push_shop_cyl(solid, f, 2.05 + sx, FL + 0.22, 1.05, 0.15, 0.16, 0.44, "#2BB8E6");
                    }
                }
                "seven" => {
                    push_shop_box(solid, f, till_x, FL + 1.14, -1.25, 0.42, 0.36, 0.42, "#DCEEF5");
                    push_shop_box(solid, f, till_x, FL + 0.99, -1.25, 0.44, 0.08, 0.44, "#008163");
                }
                "ministop" => {
                    // Ministop iconic soft-serve dispenser + golden fried-chicken glass warmer (`softserve` + `fryer`)
                    push_shop_box(solid, f, till_x, FL + 1.28, -1.10, 0.44, 0.60, 0.46, "#F2F5FA");
                    push_shop_box(solid, f, till_x, FL + 1.60, -1.10, 0.46, 0.08, 0.48, "#003894");
                    push_shop_box(solid, f, till_x - 0.23, FL + 1.24, -1.10, 0.04, 0.18, 0.26, "#FFD200");
                    // Golden fried-chicken warmer vitrine
                    push_shop_box(solid, f, till_x, FL + 1.18, -1.78, 0.48, 0.42, 0.58, "#FFE6A8");
                    push_shop_box(solid, f, till_x, FL + 1.00, -1.78, 0.50, 0.06, 0.60, "#E60012");
                    for k in 0..4 {
                        solid.push_sphere(
                            f.pt(till_x, FL + 1.12, -1.96 + k as f32 * 0.12),
                            Vec3::new(0.08, 0.055, 0.07),
                            "#C8761A",
                        );
                    }
                }
                _ => {
                    for gx in [till_x - 0.10, till_x + 0.10] {
                        push_shop_box(solid, f, gx, FL + 1.06, -1.35, 0.22, 0.18, 0.52, accent_col);
                    }
                }
            }
        }
    }
}

fn spawn_shop_folk_for_room(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    f: &ShopFrame,
    brand: VnShopBrand,
    depth: f32,
    open_now: bool,
) {
    let shirt = match brand {
        VnShopBrand::Mixue => "#1E1E1E",
        VnShopBrand::Highlands => "#9B1C21",
        VnShopBrand::Tgdd => "#FFD400",
        VnShopBrand::DienMayXanh => "#1690D8",
        VnShopBrand::CongCaPhe => "#5B6B3A",
        VnShopBrand::Katinat => "#22314F",
        VnShopBrand::PhucLong => "#0B5E36",
        VnShopBrand::LongChau => "#F3F6FA",
        VnShopBrand::CircleK => "#D7262E",
        VnShopBrand::Gs25 => "#1F5FA8",
        VnShopBrand::SevenEleven => "#0E7A5C",
        VnShopBrand::Ministop => "#003894",
        VnShopBrand::WinMartPlus => "#D21F2C",
        VnShopBrand::BachHoaXanh => "#0B8A43",
    };
    let folk_mat = ba.mat(materials, "#FFFFFF", 0.72, 0.0);
    let vis = if open_now {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let slots: [(f32, f32, f32, bool, &str, u8); 6] = [
        (-1.45, -depth + 0.75, 0.0, false, shirt, 0),
        (0.25, -depth + 0.85, 0.2, false, shirt, 1),
        (1.65, -1.65, -FRAC_PI_2, true, "#3F7CC4", 2),
        (2.15, -1.65, FRAC_PI_2, true, "#E8742A", 3),
        (-0.35, -1.15, PI, false, "#F2F2F2", 4),
        (0.75, 0.65, 0.35, false, "#2A9D8F", 5),
    ];
    for (lx, lz, lyaw, seated, s_col, role) in slots {
        let mut pb = StreetMeshBuilder::default();
        let leg_h = if seated { 0.42 } else { 0.70 };
        let torso_y = if seated { 0.66 } else { 0.96 };
        let head_y = if seated { 1.06 } else { 1.38 };
        pb.push_box(Vec3::new(-0.08, leg_h * 0.5, 0.0), Vec3::new(0.13, leg_h, 0.13), "#2B2F36");
        pb.push_box(Vec3::new(0.08, leg_h * 0.5, 0.0), Vec3::new(0.13, leg_h, 0.13), "#2B2F36");
        pb.push_box(Vec3::new(0.0, torso_y, 0.0), Vec3::new(0.34, 0.50, 0.22), s_col);
        pb.push_sphere(Vec3::new(0.0, head_y, 0.0), Vec3::splat(0.125), "#E8C2A0");
        pb.push_sphere(Vec3::new(0.0, head_y + 0.05, 0.0), Vec3::new(0.13, 0.09, 0.13), "#241E1A");
        let pmesh = ba.add_mesh(meshes, pb.build());
        let world_p = f.pt(lx, FL, lz);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            ShopFolk {
                base_pos: world_p,
                yaw: f.yaw + lyaw,
                phase: role as f32 * 1.1,
                role,
                brand,
                seated,
            },
            Mesh3d(pmesh),
            MeshMaterial3d(folk_mat.clone()),
            Transform::from_translation(world_p).with_rotation(Quat::from_rotation_y(f.yaw + lyaw)),
            vis,
        ));
    }
}

/// Wrapper preserving the default `Medium` quality signature for callers/tests.
#[allow(clippy::too_many_arguments)]
pub fn spawn_walkin_shops(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ba: &mut BackdropAssets,
    brands: &mut BrandRegistry,
    fonts: &mut FontEngine,
    fronts: &[ShopFront],
    city: &str,
    night: bool,
) -> Vec<(String, Vec3)> {
    spawn_walkin_shops_with_quality(
        commands,
        meshes,
        materials,
        images,
        ba,
        brands,
        fonts,
        fronts,
        city,
        night,
        EffectiveQuality::Medium,
        0.0,
    )
}

/// Spawns all 12 city-selectable shops with quality-scaled texture resolution (`full_res_atlases`),
/// per-brand bespoke artwork packs, TGDĐ & ĐMX dancers, Community bicycle, sliding glass doors,
/// all non-24h slatted shutters synced to opening hours, interior glow, kerb scooters, & ShopFolk.
#[allow(clippy::too_many_arguments)]
pub fn spawn_walkin_shops_with_quality(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ba: &mut BackdropAssets,
    brands: &mut BrandRegistry,
    fonts: &mut FontEngine,
    fronts: &[ShopFront],
    city: &str,
    night: bool,
    quality: EffectiveQuality,
    rain: f32,
) -> Vec<(String, Vec3)> {
    let (roster, walk_ins) = city_shop_set(city);
    let mut solid = StreetMeshBuilder::default();
    let mut glass = StreetMeshBuilder::default();
    let mut shop_mats: HashMap<&'static str, Handle<StandardMaterial>> = HashMap::new();
    let mut doors = Vec::new();
    let pool_img = ba.upload_image(images, draw_lamp_pool_tex());
    let shop_pool_mat = ba.add_material(
        materials,
        StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(pool_img),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        },
    );
    let shop_pool_mesh = ba.add_mesh(meshes, Mesh::from(Plane3d::new(Vec3::Y, Vec2::new(2.2, 1.2))));
    let today = Local::now().date_naive();
    let full_res = quality.profile().full_res_atlases;
    let init_hour = if night { 23.5 } else { 11.0 };

    for (idx, front) in fronts.iter().take(roster.len()).enumerate() {
        let chain = roster[idx];
        let f = ShopFrame::from_front(front);
        let depth = shop_depth(front.deep);
        let is_walkin = idx < walk_ins;
        let v_brand = VnShopBrand::from_chain_id(chain);

        let shop_mat = shop_mats
            .entry(chain)
            .or_insert_with(|| {
                let raw = if let Some(b) = v_brand {
                    if is_walkin {
                        draw_brand_pack(b, Some(brands), fonts, today).cell
                    } else {
                        draw_painted_chain_front(b, Some(brands), fonts, today, night && !b.is_24h())
                    }
                } else {
                    let ek = RegionalEateryKind::from_chain_id(chain).unwrap_or(RegionalEateryKind::ChoThue);
                    draw_distant_eatery_sign(ek, fonts, night)
                };
                let surf = if full_res { raw } else { raw.downsample_half() };
                let img = ba.upload_image(images, surf);
                let open = v_brand.map_or(!night, |b| is_shop_open(b, init_hour));
                let em = if night && open { 0.42 } else { 0.0 };
                ba.add_material(
                    materials,
                    StandardMaterial {
                        base_color: Color::WHITE,
                        base_color_texture: Some(img.clone()),
                        emissive: LinearRgba::new(em, em, em, 1.0),
                        emissive_texture: if night && open { Some(img) } else { None },
                        perceptual_roughness: 0.42,
                        ..default()
                    },
                )
            })
            .clone();

        // 1. Fascia lightbox sign [0, 0, 1024, 140]
        push_shop_box(&mut solid, &f, 0.0, SHOP_CEIL + SIGN_H * 0.45, 0.06, SHOP_W + 0.08, SIGN_H + 0.06, 0.24, "#2B2F36");
        let fascia_e = spawn_backdrop_uv_quad(
            commands,
            meshes,
            ba,
            shop_mat.clone(),
            1024.0,
            512.0,
            [0.0, 0.0, 1024.0, 140.0],
            f.pt(0.0, SHOP_CEIL + SIGN_H * 0.45, 0.19),
            Vec2::new(SHOP_W, SIGN_H),
            f.rot,
        );
        commands.entity(fascia_e).insert(ShopLightboxNight);

        if is_walkin {
            let brand = v_brand.unwrap_or(VnShopBrand::CircleK);
            let open_now = is_shop_open(brand, init_hour);
            let rects = brand_cell_rects(brand);
            build_chain_interior(&mut solid, &f, chain, depth);

            let pane_w = SHOP_W * 0.5 - DOOR_HALF - 0.08;
            let pane_x = DOOR_HALF + pane_w * 0.5 + 0.04;
            push_shop_box(&mut glass, &f, -pane_x, FL + 1.15, -0.02, pane_w, 2.26, 0.02, "#D8EEF7");
            push_shop_box(&mut glass, &f, pane_x, FL + 1.15, -0.02, pane_w, 2.26, 0.02, "#D8EEF7");

            // Proximity sliding 2-leaf glass door
            let leaf_mesh = ba.add_mesh(meshes, Mesh::from(Cuboid::new(DOOR_HALF - 0.04, 2.22, 0.025)));
            let leaf_mat = ba.mat_blend(materials, "#CBE8F6", 0.36, 0.12, false);
            for side in [-1.0_f32, 1.0] {
                let lx = side * (DOOR_HALF * 0.5);
                commands.spawn((
                    WorldEntity,
                    BackdropEntity,
                    ShopSlidingDoor {
                        base_center: f.pt(0.0, FL + 1.12, -0.02),
                        rot: f.rot,
                        side,
                        half_span: DOOR_HALF * 0.5,
                        open_t: 0.0,
                        brand,
                    },
                    Mesh3d(leaf_mesh.clone()),
                    MeshMaterial3d(leaf_mat.clone()),
                    Transform::from_translation(f.pt(lx, FL + 1.12, -0.02)).with_rotation(f.rot),
                ));
            }

            // UV-cropped posters, menu (only when chain has a food menu), hours badge, counter & wall band
            spawn_backdrop_uv_quad(
                commands,
                meshes,
                ba,
                shop_mat.clone(),
                1024.0,
                512.0,
                rects.poster_a,
                f.pt(-pane_x, FL + 1.25, 0.02),
                Vec2::new(0.86, 1.22),
                f.rot,
            );
            spawn_backdrop_uv_quad(
                commands,
                meshes,
                ba,
                shop_mat.clone(),
                1024.0,
                512.0,
                rects.poster_b,
                f.pt(pane_x, FL + 1.25, 0.02),
                Vec2::new(0.86, 1.22),
                f.rot,
            );
            if let Some(menu_rect) = rects.menu {
                spawn_backdrop_uv_quad(
                    commands,
                    meshes,
                    ba,
                    shop_mat.clone(),
                    1024.0,
                    512.0,
                    menu_rect,
                    f.pt(-0.9, FL + 1.82, -depth + 0.16),
                    Vec2::new(2.2, 0.96),
                    f.rot,
                );
            }
            if let Some(band_rect) = rects.band {
                spawn_backdrop_uv_quad(
                    commands,
                    meshes,
                    ba,
                    shop_mat.clone(),
                    1024.0,
                    512.0,
                    band_rect,
                    f.pt(0.0, SHOP_CEIL - 0.34, -depth + 0.15),
                    Vec2::new(SHOP_W - 0.3, 0.42),
                    f.rot,
                );
            }
            spawn_backdrop_uv_quad(
                commands,
                meshes,
                ba,
                shop_mat.clone(),
                1024.0,
                512.0,
                rects.hours,
                f.pt(DOOR_HALF + 0.24, FL + 1.48, 0.025),
                Vec2::new(0.36, 0.36),
                f.rot,
            );

            // Counter front brand panel decal (`rects.panel`) on every walk-in shop
            let (panel_pos, panel_size, panel_rot) = match brand {
                VnShopBrand::CongCaPhe => (
                    f.pt(-1.35, FL + 0.50, -depth + 1.49),
                    Vec2::new(2.10, 0.42),
                    f.rot,
                ),
                VnShopBrand::Highlands | VnShopBrand::PhucLong | VnShopBrand::Katinat => (
                    f.pt(-1.10, FL + 0.52, -depth + 1.51),
                    Vec2::new(2.60, 0.50),
                    f.rot,
                ),
                VnShopBrand::Mixue => (
                    f.pt(-0.95, FL + 0.52, -depth + 1.63),
                    Vec2::new(2.70, 0.52),
                    f.rot,
                ),
                VnShopBrand::Tgdd => (
                    f.pt(0.0, FL + 0.54, -depth + 1.18),
                    Vec2::new(2.20, 0.56),
                    f.rot,
                ),
                VnShopBrand::DienMayXanh => (
                    f.pt(-0.70, FL + 0.42, -depth + 1.12),
                    Vec2::new(2.10, 0.52),
                    f.rot,
                ),
                VnShopBrand::LongChau => (
                    f.pt(0.0, FL + 0.52, -depth + 1.69),
                    Vec2::new(3.20, 0.58),
                    f.rot,
                ),
                _ => (
                    f.pt(1.80, FL + 0.52, -1.85),
                    Vec2::new(1.85, 0.44),
                    f.rot * Quat::from_rotation_y(-FRAC_PI_2),
                ),
            };
            let panel_e = spawn_backdrop_uv_quad(
                commands,
                meshes,
                ba,
                shop_mat.clone(),
                1024.0,
                512.0,
                rects.panel,
                panel_pos,
                panel_size,
                panel_rot,
            );
            commands.entity(panel_e).insert(ShopPanelDecal);

            // Bespoke per-brand extra 3D decal (`rects.extra`: badges, A-frame, blade sign, QR stand, louvres)
            if let Some(extra_rect) = rects.extra {
                let (ex_pos, ex_size, ex_rot) = match brand {
                    VnShopBrand::Mixue => (
                        f.pt(-SHOP_W * 0.5 - 0.02, SHOP_CEIL + SIGN_H * 0.42, 0.42),
                        Vec2::new(0.62, 0.62),
                        f.rot * Quat::from_rotation_y(FRAC_PI_2),
                    ),
                    VnShopBrand::PhucLong => (
                        f.pt(2.35, FL + 0.50, 0.72),
                        Vec2::new(0.54, 0.72),
                        f.rot * Quat::from_rotation_x(-0.14),
                    ),
                    VnShopBrand::Highlands | VnShopBrand::Katinat => (
                        f.pt(-1.80, FL + 1.85, -depth + 0.16),
                        Vec2::new(0.68, 0.68),
                        f.rot,
                    ),
                    VnShopBrand::CongCaPhe => (
                        f.pt(DOOR_HALF + 0.55, FL + 1.62, 0.03),
                        Vec2::new(0.76, 0.34),
                        f.rot,
                    ),
                    VnShopBrand::LongChau => (
                        f.pt(0.0, SHOP_CEIL - 0.78, -depth + 0.16),
                        Vec2::new(SHOP_W - 0.4, 0.32),
                        f.rot,
                    ),
                    VnShopBrand::Tgdd => (
                        f.pt(0.0, FL + 0.96, -1.85),
                        Vec2::new(1.50, 0.22),
                        f.rot,
                    ),
                    VnShopBrand::DienMayXanh => (
                        f.pt(2.10, FL + 1.45, -depth + 0.18),
                        Vec2::new(0.86, 0.76),
                        f.rot,
                    ),
                    _ => (
                        f.pt(2.05, FL + 1.12, -1.42),
                        Vec2::new(0.24, 0.24),
                        f.rot * Quat::from_rotation_y(-FRAC_PI_2),
                    ),
                };
                let extra_e = spawn_backdrop_uv_quad(
                    commands,
                    meshes,
                    ba,
                    shop_mat.clone(),
                    1024.0,
                    512.0,
                    extra_rect,
                    ex_pos,
                    ex_size,
                    ex_rot,
                );
                commands.entity(extra_e).insert(ShopExtraDecal);
            }

            // Warm ShopInteriorMaterial glow ceiling panel (0.55 day / 0.85 night / 0.04 closed)
            let glow_str = if !open_now {
                0.04
            } else if night {
                0.85
            } else {
                0.55
            };
            let glow_mat = ba.mat_emissive(materials, "#FFF4DD", glow_str);
            let glow_mesh = ba.add_mesh(meshes, Mesh::from(Cuboid::new(SHOP_W - 0.5, 0.03, depth - 0.8)));
            let glow_ent = commands
                .spawn((
                    WorldEntity,
                    BackdropEntity,
                    ShopInteriorGlow { brand },
                    Mesh3d(glow_mesh),
                    MeshMaterial3d(glow_mat),
                    Transform::from_translation(f.pt(0.0, SHOP_CEIL - 0.11, -depth * 0.5))
                        .with_rotation(f.rot),
                ))
                .id();
            commands.queue(move |world: &mut World| {
                let Some(mut shop_mats) =
                    world.get_resource_mut::<Assets<crate::shaders::ShopInteriorMaterial>>()
                else {
                    return;
                };
                let warm = srgb_hex("#FFF4DD").to_linear();
                let ext_h = shop_mats.add(crate::shaders::ShopInteriorMaterial {
                    base: StandardMaterial {
                        base_color: srgb_hex("#FFF4DD"),
                        perceptual_roughness: 0.75,
                        ..default()
                    },
                    extension: crate::shaders::ShopGlowExt {
                        glow: Vec4::new(glow_str, warm.red, warm.green, warm.blue),
                    },
                });
                if let Ok(mut e) = world.get_entity_mut(glow_ent) {
                    e.remove::<MeshMaterial3d<StandardMaterial>>();
                    e.insert(MeshMaterial3d(ext_h));
                }
            });

            let doorway = f.pt(0.0, FL, 0.55);
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                CityNightShopPool { brand },
                bevy::pbr::NotShadowCaster,
                Mesh3d(shop_pool_mesh.clone()),
                MeshMaterial3d(shop_pool_mat.clone()),
                Transform::from_translation(f.pt(0.0, FL + 0.02, 1.0)).with_rotation(f.rot),
                if night && open_now {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                WalkInShopRoom {
                    chain,
                    doorway,
                    dir_out: f.dir_out,
                },
                Transform::from_translation(doorway),
            ));
            doors.push((chain.to_owned(), doorway));

            // Kerbside scooter parked cleanly outside shopfront
            push_kerb_scooter(&mut solid, &f, -2.1 + (idx % 3) as f32 * 0.35, 1.35, 0.12, "#2E6FD1");

            // Articulated hero mascots & appliances
            if brand == VnShopBrand::Mixue {
                let mut sk = StreetMeshBuilder::default();
                sk.push_sphere(Vec3::new(0.0, 0.46, 0.0), Vec3::new(0.34, 0.36, 0.32), "#FBFBF8");
                sk.push_sphere(Vec3::new(0.0, 0.96, 0.0), Vec3::new(0.27, 0.26, 0.27), "#FBFBF8");
                sk.push_cyl(Vec3::new(0.0, 0.48, -0.06), 0.30, 0.38, 0.56, 10, "#E50914");
                sk.push_cyl(Vec3::new(0.0, 0.72, 0.0), 0.23, 0.25, 0.08, 10, "#E50914");
                sk.push_cyl(Vec3::new(0.0, 1.25, 0.0), 0.14, 0.16, 0.16, 8, "#F6C343");
                for sx in [-0.09_f32, 0.09] {
                    sk.push_sphere(Vec3::new(sx, 0.98, 0.24), Vec3::splat(0.036), "#2B6CD8");
                    sk.push_sphere(Vec3::new(sx * 1.6, 0.90, 0.22), Vec3::splat(0.042), "#F7A1B5");
                }
                sk.push_bar(Vec3::new(0.32, 0.25, 0.12), Vec3::new(0.38, 1.18, 0.18), 0.025, 6, "#F6C343");
                sk.push_sphere(Vec3::new(0.38, 1.26, 0.18), Vec3::splat(0.11), "#FBFBF8");
                let sk_mesh = ba.add_mesh(meshes, sk.build());
                let sk_mat = ba.mat(materials, "#FFFFFF", 0.55, 0.05);
                let sk_pos = f.pt(-1.75, FL, 0.68);
                commands.spawn((
                    WorldEntity,
                    BackdropEntity,
                    MixueSnowKing {
                        base_y: sk_pos.y,
                        base_yaw: f.yaw,
                    },
                    Mesh3d(sk_mesh),
                    MeshMaterial3d(sk_mat),
                    Transform::from_translation(sk_pos).with_rotation(f.rot),
                ));
            } else if brand == VnShopBrand::Tgdd {
                spawn_tgdd_air_dancer(commands, meshes, materials, ba, &f, open_now, rain);
            } else if brand == VnShopBrand::DienMayXanh {
                spawn_dmx_blue_dancer_and_appliances(
                    commands,
                    meshes,
                    materials,
                    ba,
                    &f,
                    &shop_mat,
                    depth,
                    open_now,
                    rain,
                );
            } else if brand == VnShopBrand::Ministop {
                // Dry afternoon (`14:00–20:00`) mother & child sharing a soft-serve cone outside Ministop
                let mut mp = StreetMeshBuilder::default();
                // Mother
                mp.push_box(Vec3::new(-0.18, 0.35, 0.0), Vec3::new(0.14, 0.70, 0.14), "#2B3A55");
                mp.push_box(Vec3::new(-0.02, 0.35, 0.0), Vec3::new(0.14, 0.70, 0.14), "#2B3A55");
                mp.push_box(Vec3::new(-0.10, 0.96, 0.0), Vec3::new(0.34, 0.50, 0.22), "#E87A90");
                mp.push_sphere(Vec3::new(-0.10, 1.38, 0.0), Vec3::splat(0.125), "#F2C6A0");
                mp.push_sphere(Vec3::new(-0.10, 1.44, -0.02), Vec3::new(0.13, 0.10, 0.13), "#241E1A");
                // Child holding soft-serve cone
                mp.push_box(Vec3::new(0.28, 0.21, 0.04), Vec3::new(0.10, 0.42, 0.10), "#3A4E6E");
                mp.push_box(Vec3::new(0.38, 0.21, 0.04), Vec3::new(0.10, 0.42, 0.10), "#3A4E6E");
                mp.push_box(Vec3::new(0.33, 0.60, 0.04), Vec3::new(0.24, 0.36, 0.16), "#FFD200");
                mp.push_sphere(Vec3::new(0.33, 0.88, 0.04), Vec3::splat(0.10), "#F2C6A0");
                mp.push_cyl(Vec3::new(0.20, 0.74, 0.18), 0.03, 0.008, 0.10, 8, "#D49B54");
                mp.push_sphere(Vec3::new(0.20, 0.82, 0.18), Vec3::splat(0.045), "#FFFDF5");
                let mp_mesh = ba.add_mesh(meshes, mp.build());
                let mp_mat = ba.mat(materials, "#FFFFFF", 0.72, 0.0);
                let show_pair = rain < 0.05 && (14.0..=20.0).contains(&init_hour);
                commands.spawn((
                    WorldEntity,
                    BackdropEntity,
                    MinistopSoftServePair,
                    Mesh3d(mp_mesh),
                    MeshMaterial3d(mp_mat),
                    Transform::from_translation(f.pt(-1.65, FL, 0.95)).with_rotation(f.rot),
                    if show_pair { Visibility::Inherited } else { Visibility::Hidden },
                ));
            }

            // Rolling slatted security shutter for ALL non-24h walk-in shops
            if !brand.is_24h() {
                let mut sb = StreetMeshBuilder::default();
                let h_tot = 2.28_f32;
                let slats = 18usize;
                let sh = h_tot / slats as f32;
                for s in 0..slats {
                    let sy = -h_tot * 0.5 + (s as f32 + 0.5) * sh;
                    sb.push_box(
                        Vec3::new(0.0, sy, 0.0),
                        Vec3::new(SHOP_W - 0.16, sh * 0.92, 0.05),
                        if s % 2 == 0 { "#9AA2AD" } else { "#AEB5BF" },
                    );
                }
                let shutter_mesh = ba.add_mesh(meshes, sb.build());
                let shutter_mat = ba.mat(materials, "#FFFFFF", 0.50, 0.45);
                let open_y = FL + 2.38;
                let closed_y = FL + 1.14;
                let cur_y = if open_now { open_y } else { closed_y };
                commands.spawn((
                    WorldEntity,
                    BackdropEntity,
                    ShopNightShutter {
                        brand,
                        open_y,
                        closed_y,
                        roll: if open_now { 0.0 } else { 1.0 },
                    },
                    Mesh3d(shutter_mesh),
                    MeshMaterial3d(shutter_mat),
                    Transform::from_translation(f.pt(0.0, cur_y, 0.015)).with_rotation(f.rot),
                    if open_now { Visibility::Hidden } else { Visibility::Inherited },
                ));
            }

            spawn_shop_folk_for_room(commands, meshes, materials, ba, &f, brand, depth, open_now);
        } else {
            // Distant painted chain storefront OR regional eatery (#9–12 / #11–12)
            let store_e = spawn_backdrop_uv_quad(
                commands,
                meshes,
                ba,
                shop_mat,
                1024.0,
                512.0,
                [0.0, 140.0, 1024.0, 372.0],
                f.pt(0.0, FL + 1.18, 0.04),
                Vec2::new(SHOP_W - 0.2, 2.32),
                f.rot,
            );
            commands.entity(store_e).insert(ShopLightboxNight);
        }
    }

    let solid_mat = ba.mat(materials, "#FFFFFF", 0.72, 0.05);
    solid.spawn(commands, meshes, ba, solid_mat);
    let glass_mat = ba.mat_blend(materials, "#D6ECF7", 0.13, 0.08, false);
    glass.spawn(commands, meshes, ba, glass_mat);

    doors
}

#[derive(SystemParam)]
pub struct ShopAnimParams<'w, 's> {
    time: Res<'w, Time>,
    lighting: Option<Res<'w, LightingState>>,
    clock_override: Option<Res<'w, StreetClockOverride>>,
    life: Option<Res<'w, OfficeLifeState>>,
    fp: Option<Res<'w, FirstPersonController>>,
    audio: Option<ResMut<'w, SfxEngine>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    shop_materials: Option<ResMut<'w, Assets<crate::shaders::ShopInteriorMaterial>>>,
    snow_kings: Query<'w, 's, (&'static MixueSnowKing, &'static mut Transform), (Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    dancers: Query<'w, 's, (&'static TgddTubeDancer, &'static mut Transform, &'static mut Visibility), (Without<MixueSnowKing>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    arms: Query<'w, 's, (&'static TgddTubeArm, &'static mut Transform, &'static mut Visibility), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    dmx_dancer: Query<'w, 's, (&'static DmxBlueDancer, &'static mut Transform, &'static mut Visibility), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    fans: Query<'w, 's, (&'static DmxStandFan, &'static mut Transform), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    shutters: Query<'w, 's, (&'static mut ShopNightShutter, &'static mut Transform, &'static mut Visibility), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    doors: Query<'w, 's, (&'static mut ShopSlidingDoor, &'static mut Transform), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopFolk>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    folks: Query<'w, 's, (&'static ShopFolk, &'static mut Transform, &'static mut Visibility), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<CityNightShopPool>, Without<MinistopSoftServePair>)>,
    shop_pools: Query<'w, 's, (&'static CityNightShopPool, &'static mut Visibility), (Without<MixueSnowKing>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<DmxStandFan>, Without<ShopNightShutter>, Without<ShopSlidingDoor>, Without<ShopFolk>, Without<MinistopSoftServePair>)>,
    ministop_pairs: Query<'w, 's, &'static mut Visibility, (With<MinistopSoftServePair>, Without<TgddTubeDancer>, Without<TgddTubeArm>, Without<DmxBlueDancer>, Without<ShopNightShutter>, Without<ShopFolk>, Without<CityNightShopPool>)>,
    glows: Query<'w, 's, (&'static ShopInteriorGlow, &'static MeshMaterial3d<StandardMaterial>)>,
    ext_glows: Query<'w, 's, (&'static ShopInteriorGlow, &'static MeshMaterial3d<crate::shaders::ShopInteriorMaterial>)>,
}

/// Zero-allocation Update system animating Mixue Snow King, TGDĐ 6-segment blower dancer,
/// ĐMX blue dancer & stand fans, proximity-sliding 2-leaf doors, non-24h shutters, interior glow, & ShopFolk.
pub fn animate_walkin_shops_system(mut p: ShopAnimParams) {
    let dt = p.time.delta_secs().min(0.05);
    let t = p.time.elapsed_secs();
    let rain = p.life.as_deref().map_or(0.0, |l| l.rain_intensity);
    let (hour, weekday) = if let Some(ov) = p.clock_override.as_deref() {
        (ov.hour, ov.weekday)
    } else {
        let now_local = Local::now();
        let h = p.lighting.as_deref().map_or(11.0, |l| {
            l.photo_hour.unwrap_or(if l.is_night() { 23.5 } else { 11.0 })
        });
        (h, now_local.weekday())
    };
    let walker_pos = p.fp.as_deref().and_then(|fp| fp.on_street.then_some(fp.pos));
    let weekend_eve_dry = matches!(weekday, Weekday::Sat | Weekday::Sun)
        && (17.0..=21.5).contains(&hour)
        && rain < 0.05;

    for (sk, mut tf) in &mut p.snow_kings {
        let amp = if weekend_eve_dry { 1.45 } else { 1.0 };
        let bounce = (t * 4.2 * amp).sin().abs() * 0.10 * amp;
        let sway = (t * 2.1 * amp).sin() * 0.22 * amp;
        tf.translation.y = sk.base_y + bounce;
        tf.rotation = Quat::from_rotation_y(sk.base_yaw + sway) * Quat::from_rotation_z((t * 4.2).cos() * 0.08 * amp);
        if weekend_eve_dry
            && walker_pos.is_some_and(|w| w.distance(Vec2::new(tf.translation.x, tf.translation.z)) < 5.0)
            && let Some(eng) = p.audio.as_deref_mut()
        {
            eng.play_sfx(SfxKind::Mixue);
        }
    }

    let tgdd_active = is_shop_open(VnShopBrand::Tgdd, hour) && rain < 0.05;
    let flop = if (t % 9.0) < 1.1 {
        ((t % 9.0) / 1.1 * PI).sin()
    } else {
        0.0
    };
    for (d, mut tf, mut vis) in &mut p.dancers {
        *vis = if tgdd_active { Visibility::Inherited } else { Visibility::Hidden };
        if !tgdd_active {
            continue;
        }
        let k = d.seg_idx as f32;
        let whip = (t * 4.2 - k * 0.8).sin() * (0.06 + k * 0.04) + if d.seg_idx == 3 { flop * 0.28 } else { 0.0 };
        let sway_z = (t * 3.1 - k * 0.6).cos() * 0.05;
        let local = Vec3::new(whip, k * 0.34, sway_z);
        tf.translation = d.base_pos + d.base_rot * local;
        tf.rotation = d.base_rot * Quat::from_rotation_z(-whip * 0.9) * Quat::from_rotation_x(sway_z);
    }
    for (arm, mut tf, mut vis) in &mut p.arms {
        *vis = if tgdd_active { Visibility::Inherited } else { Visibility::Hidden };
        if !tgdd_active {
            continue;
        }
        tf.rotation = arm.base_rot
            * Quat::from_rotation_z(arm.side * (0.5 + (t * 6.5 + arm.side).sin() * 0.65))
            * Quat::from_rotation_x((t * 5.0 + arm.side).cos() * 0.35);
    }

    let dmx_open = is_shop_open(VnShopBrand::DienMayXanh, hour);
    let dmx_active = dmx_open && rain < 0.05 && (9.0..=21.0).contains(&hour);
    for (dd, mut tf, mut vis) in &mut p.dmx_dancer {
        *vis = if dmx_active { Visibility::Inherited } else { Visibility::Hidden };
        if dmx_active {
            let hop = (t * 4.4).sin().max(0.0) * 0.06;
            tf.translation = dd.base_pos + Vec3::new(0.0, hop, 0.0);
            tf.rotation = dd.base_rot * Quat::from_rotation_y((t * 1.1).sin() * 0.35) * Quat::from_rotation_z((t * 2.2).sin() * 0.12);
        }
    }
    let ministop_pair_vis = if rain < 0.05 && (14.0..=20.0).contains(&hour) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut vis in &mut p.ministop_pairs {
        *vis = ministop_pair_vis;
    }
    for (fan, mut tf) in &mut p.fans {
        if dmx_open {
            tf.rotate_local_x(dt * (14.0 + fan.idx as f32 * 2.0));
            let _ = fan.base_rot;
        }
    }

    for (mut sh, mut tf, mut vis) in &mut p.shutters {
        let want = if is_shop_open(sh.brand, hour) { 0.0 } else { 1.0 };
        let delta = (want - sh.roll).clamp(-dt * 1.2, dt * 1.2);
        sh.roll = (sh.roll + delta).clamp(0.0, 1.0);
        tf.translation.y = sh.open_y + (sh.closed_y - sh.open_y) * sh.roll;
        *vis = if sh.roll > 0.02 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (mut door, mut tf) in &mut p.doors {
        let open = is_shop_open(door.brand, hour);
        let near = walker_pos.is_some_and(|w| w.distance(Vec2::new(door.base_center.x, door.base_center.z)) < 1.7);
        let want = if open && near { 1.0 } else { 0.0 };
        if want > 0.5 && door.open_t <= 0.01 && door.side < 0.0
            && let Some(eng) = p.audio.as_deref_mut()
        {
            eng.play_sfx(SfxKind::Ding);
        }
        let step = (want - door.open_t).clamp(-dt * 2.6, dt * 2.6);
        door.open_t = (door.open_t + step).clamp(0.0, 1.0);
        let slide = door.half_span + door.open_t * (door.half_span * 1.45);
        tf.translation = door.base_center + door.rot * Vec3::new(door.side * slide, 0.0, 0.0);
    }

    for (folk, mut tf, mut vis) in &mut p.folks {
        let open = is_shop_open(folk.brand, hour);
        *vis = if open { Visibility::Inherited } else { Visibility::Hidden };
        if !open {
            continue;
        }
        let bob = if folk.seated { 0.0 } else { (t * 3.0 + folk.phase).sin().abs() * 0.025 };
        tf.translation = folk.base_pos + Vec3::new(0.0, bob, 0.0);
        tf.rotation = Quat::from_rotation_y(folk.yaw + (t * 0.8 + folk.phase).sin() * 0.10);
    }

    let is_night_mode = p.lighting.as_deref().is_some_and(LightingState::is_night);
    for (pool, mut vis) in &mut p.shop_pools {
        *vis = if is_night_mode && is_shop_open(pool.brand, hour) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if let Some(shop_mats) = p.shop_materials.as_deref_mut() {
        for (glow, mh) in &p.ext_glows {
            if let Some(m) = shop_mats.get_mut(&mh.0) {
                m.extension.glow.x = if !is_shop_open(glow.brand, hour) {
                    0.04
                } else if is_night_mode {
                    0.85
                } else {
                    0.55
                };
            }
        }
    }
    if let Some(mats) = p.materials.as_deref_mut() {
        let warm = srgb_hex("#FFF4DD").to_linear();
        for (glow, mh) in &p.glows {
            if let Some(m) = mats.get_mut(&mh.0) {
                let s = if !is_shop_open(glow.brand, hour) {
                    0.04
                } else if is_night_mode {
                    0.85
                } else {
                    0.55
                };
                m.emissive = LinearRgba::new(warm.red * s, warm.green * s, warm.blue * s, 1.0);
            }
        }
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
    fn shops_walkin_spawns_10_hcm_walkin_rooms_animated_mascots_shutters_and_purges_zero_leaks() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let mut brands = BrandRegistry::new(assets_dir);

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(BackdropAssets::default());

        let (set, walk_ins) = city_shop_set("hcm");
        assert_eq!(set.len(), 12);
        assert_eq!(walk_ins, 11);

        let doors = world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
                        let mut cmds = world.commands();
                        let grid = spawn_city_grid(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &spec, false);
                        spawn_walkin_shops_with_quality(
                            &mut cmds,
                            &mut meshes,
                            &mut mats,
                            &mut imgs,
                            &mut ba,
                            &mut brands,
                            &mut fonts,
                            &grid.shop_fronts,
                            "hcm",
                            false,
                            EffectiveQuality::High,
                            0.0,
                        )
                    })
                })
            })
        });
        world.flush();

        assert_eq!(doors.len(), 11, "HCM must spawn 11 walk-in shop doorways (incl. restored Ministop)");
        assert_eq!(world.query::<&WalkInShopRoom>().iter(&world).count(), 11);
        assert!(world.query::<&MixueSnowKing>().iter(&world).count() >= 1);
        assert_eq!(world.query::<&TgddTubeDancer>().iter(&world).count(), 6);
        assert!(world.query::<&DmxBlueDancer>().iter(&world).count() >= 1);
        assert_eq!(world.query::<&DmxStandFan>().iter(&world).count(), 3);
        assert_eq!(world.query::<&ShopSlidingDoor>().iter(&world).count(), 22);
        assert_eq!(world.query::<&ShopFolk>().iter(&world).count(), 66);
        // 11 HCM walk-in shops minus GS25 & Ministop (24h) = 9 non-24h slatted shutters
        assert_eq!(world.query::<&ShopNightShutter>().iter(&world).count(), 9);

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
    fn non_24h_shops_shutter_at_2am_while_24h_convenience_stays_open() {
        assert!(!is_shop_open(VnShopBrand::Mixue, 2.0));
        assert!(!is_shop_open(VnShopBrand::CongCaPhe, 23.5));
        assert!(is_shop_open(VnShopBrand::CircleK, 2.0));
        assert!(is_shop_open(VnShopBrand::Gs25, 3.0));
        assert!(is_shop_open(VnShopBrand::SevenEleven, 4.0));
        assert!(is_shop_open(VnShopBrand::Tgdd, 10.0));
        assert!(!is_shop_open(VnShopBrand::DienMayXanh, 22.5));
    }

    #[test]
    fn walkin_interiors_use_shop_interior_material() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let mut brands = BrandRegistry::new(assets_dir);

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(Assets::<crate::shaders::ShopInteriorMaterial>::default());
        world.insert_resource(BackdropAssets::default());

        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut ba: Mut<BackdropAssets>| {
                        let mut cmds = world.commands();
                        let grid = spawn_city_grid(&mut cmds, &mut meshes, &mut mats, &mut imgs, &mut ba, &spec, false);
                        spawn_walkin_shops_with_quality(
                            &mut cmds,
                            &mut meshes,
                            &mut mats,
                            &mut imgs,
                            &mut ba,
                            &mut brands,
                            &mut fonts,
                            &grid.shop_fronts,
                            "hcm",
                            false,
                            EffectiveQuality::High,
                            0.0,
                        );
                    })
                })
            })
        });
        world.flush();

        let ext_count = world
            .query_filtered::<&MeshMaterial3d<crate::shaders::ShopInteriorMaterial>, With<ShopInteriorGlow>>()
            .iter(&world)
            .count();
        assert_eq!(
            ext_count,
            city_shop_set("hcm").1,
            "every walk-in shop interior glow panel must use ShopInteriorMaterial, got {ext_count}"
        );
    }

    #[test]
    fn spawns_ministop_and_counter_panel_extra_decals() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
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
                        spawn_walkin_shops_with_quality(
                            &mut cmds,
                            &mut meshes,
                            &mut mats,
                            &mut imgs,
                            &mut ba,
                            &mut brands,
                            &mut fonts,
                            &grid.shop_fronts,
                            "hcm",
                            false,
                            EffectiveQuality::High,
                            0.0,
                        );
                    })
                })
            })
        });
        world.flush();

        let walk_in_count = city_shop_set("hcm").1;
        assert!(
            world
                .query::<&WalkInShopRoom>()
                .iter(&world)
                .any(|r| r.chain == "ministop"),
            "HCM must spawn a walk-in Ministop shop"
        );
        assert_eq!(
            world.query::<&ShopPanelDecal>().iter(&world).count(),
            walk_in_count,
            "every walk-in shop must mount its rects.panel counter decal"
        );
        assert_eq!(
            world.query::<&ShopExtraDecal>().iter(&world).count(),
            walk_in_count,
            "every walk-in shop with rects.extra must mount its 3D extra decal"
        );
        assert_eq!(
            world.query::<&MinistopSoftServePair>().iter(&world).count(),
            1,
            "Ministop must spawn its dry-afternoon mother+child soft-serve pair"
        );
        assert!(is_shop_open(VnShopBrand::Ministop, 3.0), "Ministop is open 24/7");
    }
}
