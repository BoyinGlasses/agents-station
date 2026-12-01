//! Workflow-driven office life systems:
//! - Commit `Postbox` + postman arrival on `git push` (`post.js`)
//! - `Incidents` red warning strobes on 3 failures / 5 min (`incidents.js`)
//! - `Quota` break countdown board (`"HẾT QUOTA"`, `quota.js`)
//! - Server-room `Tests` lamp board (`tests.js`)
//! - Live `Trophies` cabinet reading `data/totals.json` (`trophies.js`)
//! - Whiteboard `Photostrips` reading up to 6 thumbnails from `data/shots/` (`photostrips.js`)

use crate::layout::LayoutSpec;
use crate::life::OfficeLifeState;
use crate::palette::{
    WorldEntity, WorldPalette, spawn_box_rot, spawn_cyl, spawn_cyl_rot, spawn_quad,
};
use crate::SharedFontEngine;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use station_canvas2d::boards_and_social::{
    PhotostripInput, StripPerson, TestRowSnap, draw_photostrip, draw_quota_board_live,
    draw_tests_board_live,
};
use station_canvas2d::{Canvas2d, FontEngine, RgbaSurface, TextAlign, hex};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::f32::consts::{FRAC_PI_2, PI};
use std::hash::{Hash, Hasher};
use std::path::Path;

/// Mirrors `station_core::store::trophies::MILESTONES` without forcing `station-3d` to mmap `station-core`.
const TROPHY_MILESTONES: [(&str, &str, &str, u8); 21] = [
    ("p100", "prompts", "cup", 1),
    ("p1k", "prompts", "cup", 2),
    ("p10k", "prompts", "cup", 3),
    ("e1k", "edit", "cup", 1),
    ("e10k", "edit", "cup", 2),
    ("e100k", "edit", "cup", 3),
    ("c1k", "cmd", "star", 1),
    ("c10k", "cmd", "star", 2),
    ("c100k", "cmd", "star", 3),
    ("r1k", "read", "book", 1),
    ("r10k", "read", "book", 2),
    ("r100k", "read", "book", 3),
    ("d1", "deploy", "rocket", 1),
    ("d10", "deploy", "rocket", 2),
    ("d100", "deploy", "rocket", 3),
    ("s10", "sessions", "medal", 1),
    ("s100", "sessions", "medal", 2),
    ("s1k", "sessions", "medal", 3),
    ("days7", "days", "medal", 1),
    ("days30", "days", "medal", 2),
    ("days100", "days", "medal", 3),
];

pub const MAX_PHOTOSTRIPS: usize = 6;
pub const MAX_TEST_ROWS: usize = 8;
pub const MAX_TROPHY_SLOTS: usize = 9;
pub const PHOTOSTRIP_THUMB_MAX_W: u32 = 128;
pub const PHOTOSTRIP_THUMB_MAX_H: u32 = 192;
const INCIDENT_WINDOW_SECS: f32 = 300.0;
const INCIDENT_DURATION_SECS: f32 = 25.0;
const TEST_LAMP_FADE_SECS: f32 = 180.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PostmanStage {
    #[default]
    Offstage,
    Arriving,
    Collecting,
    Departing,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct PostboxState {
    pub in_box: usize,
    pub today_commits: usize,
    pub push_due_secs: f32,
    pub postman_stage: PostmanStage,
    pub stage_elapsed: f32,
    pub door_open: f32,
}

impl PostboxState {
    pub fn on_commit(&mut self) {
        self.in_box = self.in_box.saturating_add(1);
        self.today_commits = self.today_commits.saturating_add(1);
    }

    pub fn on_push(&mut self) {
        if self.postman_stage == PostmanStage::Offstage && self.push_due_secs <= 0.0 {
            self.push_due_secs = 2.0;
        }
    }
}

#[derive(Resource, Debug, Clone)]
pub struct IncidentState {
    pub fail_ring: [f32; 8],
    pub fail_count: usize,
    pub incident_until: f32,
    pub sim_secs: f32,
}

impl Default for IncidentState {
    fn default() -> Self {
        Self {
            fail_ring: [0.0; 8],
            fail_count: 0,
            incident_until: 0.0,
            sim_secs: 0.0,
        }
    }
}

impl IncidentState {
    pub fn record_failure(&mut self) {
        let now = self.sim_secs;
        // Compact expired timestamps in-place (zero allocations)
        let mut keep = 0usize;
        for i in 0..self.fail_count.min(self.fail_ring.len()) {
            if now - self.fail_ring[i] <= INCIDENT_WINDOW_SECS {
                self.fail_ring[keep] = self.fail_ring[i];
                keep += 1;
            }
        }
        if keep < self.fail_ring.len() {
            self.fail_ring[keep] = now;
            keep += 1;
        } else {
            self.fail_ring.rotate_left(1);
            self.fail_ring[self.fail_ring.len() - 1] = now;
        }
        self.fail_count = keep;

        if self.fail_count >= 3 && now >= self.incident_until {
            self.fail_count = 0;
            self.incident_until = now + INCIDENT_DURATION_SECS;
        }
    }

    pub fn is_active(&self) -> bool {
        self.incident_until > self.sim_secs
    }
}

#[derive(Resource, Debug, Clone, Default)]
pub struct QuotaBoardState {
    pub exhausted: bool,
    pub remaining_secs: f32,
    pub fold: f32,
    pub blink_on: bool,
}

impl QuotaBoardState {
    pub fn set_exhausted(&mut self, exhausted: bool, remaining_secs: f32) {
        self.exhausted = exhausted;
        self.remaining_secs = remaining_secs.max(0.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TestRunStatus {
    #[default]
    Idle,
    Running,
    Pass,
    Fail,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TestLampRow {
    pub status: TestRunStatus,
    pub updated_at: f32,
}

#[derive(Resource, Debug, Clone)]
pub struct TestsBoardState {
    pub rows: [TestLampRow; MAX_TEST_ROWS],
    pub sim_secs: f32,
}

impl Default for TestsBoardState {
    fn default() -> Self {
        Self {
            rows: [TestLampRow::default(); MAX_TEST_ROWS],
            sim_secs: 0.0,
        }
    }
}

impl TestsBoardState {
    pub fn set_row(&mut self, row: usize, status: TestRunStatus) {
        if row < MAX_TEST_ROWS {
            self.rows[row] = TestLampRow {
                status,
                updated_at: self.sim_secs,
            };
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrophyEntry {
    pub kind: &'static str,
    pub tier: u8,
}

#[derive(Resource, Debug, Clone)]
pub struct TrophiesShelfState {
    pub entries: Vec<TrophyEntry>,
    pub has_plaque: bool,
    pub dirty: bool,
    pub last_sig: Option<(u64, u64)>,
    pub needs_sync: bool,
    pub last_celebrated_count: usize,
}

impl Default for TrophiesShelfState {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            has_plaque: false,
            dirty: false,
            last_sig: None,
            needs_sync: true,
            last_celebrated_count: 0,
        }
    }
}

fn file_mtime_ms_and_len(meta: &std::fs::Metadata) -> (u64, u64) {
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    (mtime_ms, meta.len())
}

impl TrophiesShelfState {
    /// Parses `data/totals.json` (`TrophyStore` schema) and selects the highest reached tier
    /// (`1=Bronze`, `2=Silver`, `3=Gold`) per milestone category, capped at `MAX_TROPHY_SLOTS`.
    /// Skips disk read + JSON parse when `(mtime_ms, len)` is unchanged and `needs_sync == false`.
    pub fn load_from_totals_json(&mut self, path: &Path) -> usize {
        let sig = std::fs::metadata(path).ok().map(|m| file_mtime_ms_and_len(&m));
        if !self.needs_sync && sig == self.last_sig {
            return self.entries.len();
        }
        let Some(sig) = sig else {
            self.last_sig = None;
            self.needs_sync = false;
            return self.entries.len();
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return self.entries.len();
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return self.entries.len();
        };
        let Some(earned) = val.get("earned").and_then(|v| v.as_object()) else {
            return self.entries.len();
        };
        self.has_plaque = earned.contains_key("open");

        let mut best_by_cat: HashMap<&'static str, TrophyEntry> = HashMap::new();
        for &(id, cat, kind, tier) in &TROPHY_MILESTONES {
            if !earned.contains_key(id) {
                continue;
            }
            best_by_cat
                .entry(cat)
                .and_modify(|cur| {
                    if tier > cur.tier {
                        *cur = TrophyEntry { kind, tier };
                    }
                })
                .or_insert(TrophyEntry { kind, tier });
        }

        // Deterministic slot order matching milestone categories
        let cat_order = ["prompts", "edit", "cmd", "read", "deploy", "sessions", "days"];
        self.entries.clear();
        for cat in cat_order {
            if let Some(entry) = best_by_cat.get(cat) {
                if self.entries.len() < MAX_TROPHY_SLOTS {
                    self.entries.push(*entry);
                }
            }
        }
        self.last_sig = Some(sig);
        self.needs_sync = false;
        self.dirty = true;
        self.entries.len()
    }
}

#[derive(Resource, Debug, Clone)]
pub struct PhotostripsState {
    pub loaded_paths: Vec<String>,
    pub dirty: bool,
    pub last_sig: Vec<(String, u64, u64)>,
    pub slot_images: [Option<Handle<Image>>; MAX_PHOTOSTRIPS],
    pub needs_sync: bool,
}

impl Default for PhotostripsState {
    fn default() -> Self {
        Self {
            loaded_paths: Vec::new(),
            dirty: false,
            last_sig: Vec::new(),
            slot_images: std::array::from_fn(|_| None),
            needs_sync: true,
        }
    }
}

fn compute_shots_signature(shots_dir: &Path) -> Vec<(String, u64, u64)> {
    let Ok(entries) = std::fs::read_dir(shots_dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, u64, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !path.is_file() {
                return None;
            }
            let ext = path.extension()?.to_str()?.to_ascii_lowercase();
            if matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                let (mtime_ms, len) = e
                    .metadata()
                    .ok()
                    .map(|m| file_mtime_ms_and_len(&m))
                    .unwrap_or((0, 0));
                Some((path.to_string_lossy().into_owned(), mtime_ms, len))
            } else {
                None
            }
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    if files.len() > MAX_PHOTOSTRIPS {
        let drain = files.len() - MAX_PHOTOSTRIPS;
        files.drain(..drain);
    }
    files
}

impl PhotostripsState {
    /// Marks state dirty after a 3D world rebuild so handles are re-uploaded cleanly into the new palette.
    pub fn mark_world_rebuilt(&mut self) {
        self.slot_images = std::array::from_fn(|_| None);
        self.needs_sync = true;
    }

    /// Scans `data/shots/` safely (returns 0 if missing), keeping up to `MAX_PHOTOSTRIPS` (6)
    /// newest PNG/JPEG paths sorted lexicographically newest-last.
    pub fn scan_shots_dir(&mut self, shots_dir: &Path) -> usize {
        let sig = compute_shots_signature(shots_dir);
        if !self.needs_sync && sig == self.last_sig {
            return self.loaded_paths.len();
        }
        self.loaded_paths = sig.iter().map(|(p, _, _)| p.clone()).collect();
        self.last_sig = sig;
        self.dirty = true;
        self.needs_sync = false;
        self.loaded_paths.len()
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct PostboxDoor;

#[derive(Component, Debug, Clone, Copy)]
pub struct PostboxLetterTip(pub usize);

#[derive(Component, Debug, Clone, Copy)]
pub struct PostmanActor {
    pub home_pos: Vec3,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct IncidentAlarmLight;

#[derive(Component, Debug, Clone, Copy)]
pub struct QuotaBoardRoot;

#[derive(Component, Debug, Clone)]
pub struct QuotaBoardScreen {
    pub screen_mat: Handle<StandardMaterial>,
    pub last_sec: i32,
    pub last_blink: bool,
}

#[derive(Component, Debug, Clone)]
pub struct TestsBoardScreen {
    pub screen_mat: Handle<StandardMaterial>,
    pub last_hash: u64,
}

#[derive(Component, Debug, Clone)]
pub struct TestLampLed {
    pub row: usize,
    pub mat: Handle<StandardMaterial>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrophyShape {
    Cup = 0,
    Star = 1,
    Book = 2,
    Rocket = 3,
    Medal = 4,
}

pub fn trophy_shape_for_kind(kind: &str) -> TrophyShape {
    match kind {
        "star" => TrophyShape::Star,
        "book" => TrophyShape::Book,
        "rocket" => TrophyShape::Rocket,
        "medal" => TrophyShape::Medal,
        _ => TrophyShape::Cup,
    }
}

fn push_mesh_box(
    pos: &mut Vec<[f32; 3]>,
    norm: &mut Vec<[f32; 3]>,
    uv: &mut Vec<[f32; 2]>,
    idx: &mut Vec<u32>,
    xform: Mat4,
    half: Vec3,
) {
    let corners = [
        ([-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0], [0.0, 0.0, 1.0]),
        ([1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [0.0, 0.0, -1.0]),
        ([1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [1.0, 0.0, 0.0]),
        ([-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0], [-1.0, 0.0, 0.0]),
        ([-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0], [0.0, -1.0, 0.0]),
    ];
    let nmat = Mat3::from_mat4(xform).inverse().transpose();
    for (p0, p1, p2, p3, n) in corners {
        let base = pos.len() as u32;
        let wn = (nmat * Vec3::from_array(n)).normalize_or_zero().to_array();
        for (p, uvv) in [(p0, [0.0, 0.0]), (p1, [1.0, 0.0]), (p2, [1.0, 1.0]), (p3, [0.0, 1.0])] {
            let wp = xform.transform_point3(Vec3::from_array(p) * half);
            pos.push(wp.to_array());
            norm.push(wn);
            uv.push(uvv);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

fn push_mesh_cyl(
    pos: &mut Vec<[f32; 3]>,
    norm: &mut Vec<[f32; 3]>,
    uv: &mut Vec<[f32; 2]>,
    idx: &mut Vec<u32>,
    xform: Mat4,
    r_top: f32,
    r_bot: f32,
    height: f32,
    segs: usize,
) {
    let nmat = Mat3::from_mat4(xform).inverse().transpose();
    let hy = height * 0.5;
    let base = pos.len() as u32;
    let dy = r_bot - r_top;
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let sn = Vec3::new(c * height, dy, s * height).normalize_or_zero();
        let wn = (nmat * sn).normalize_or_zero().to_array();
        let u = i as f32 / segs as f32;
        pos.push(xform.transform_point3(Vec3::new(c * r_bot, -hy, s * r_bot)).to_array());
        norm.push(wn);
        uv.push([u, 0.0]);
        pos.push(xform.transform_point3(Vec3::new(c * r_top, hy, s * r_top)).to_array());
        norm.push(wn);
        uv.push([u, 1.0]);
    }
    for i in 0..segs {
        let b0 = base + (i * 2) as u32;
        idx.extend_from_slice(&[b0, b0 + 2, b0 + 1, b0 + 1, b0 + 2, b0 + 3]);
    }
    for (y, rr, ny) in [(hy, r_top, 1.0_f32), (-hy, r_bot, -1.0)] {
        if rr <= 1e-4 {
            continue;
        }
        let c_idx = pos.len() as u32;
        let wn = (nmat * Vec3::new(0.0, ny, 0.0)).normalize_or_zero().to_array();
        pos.push(xform.transform_point3(Vec3::new(0.0, y, 0.0)).to_array());
        norm.push(wn);
        uv.push([0.5, 0.5]);
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            pos.push(xform.transform_point3(Vec3::new(c * rr, y, s * rr)).to_array());
            norm.push(wn);
            uv.push([0.5 + c * 0.5, 0.5 + s * 0.5]);
        }
        for i in 0..segs {
            let i0 = c_idx + 1 + i as u32;
            let i1 = c_idx + 1 + ((i + 1) % segs) as u32;
            if ny > 0.0 {
                idx.extend_from_slice(&[c_idx, i1, i0]);
            } else {
                idx.extend_from_slice(&[c_idx, i0, i1]);
            }
        }
    }
}

/// Builds one of the 5 sculpted Golden Oracle `trophies.js:28-46` figurine meshes
/// (`Cup`, `Star`, `Book`, `Rocket`, `Medal`), sitting on `y = 0` and facing `+Z`.
pub fn build_trophy_mesh(shape: TrophyShape) -> Mesh {
    let mut pos = Vec::new();
    let mut norm = Vec::new();
    let mut uv = Vec::new();
    let mut idx = Vec::new();

    match shape {
        TrophyShape::Cup => {
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.012, 0.0)), 0.036, 0.046, 0.024, 16);
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.055, 0.0)), 0.011, 0.015, 0.062, 12);
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.132, 0.0)), 0.064, 0.024, 0.095, 18);
            for sx in [-1.0_f32, 1.0] {
                push_mesh_box(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(sx * 0.072, 0.145, 0.0)), Vec3::new(0.014, 0.034, 0.010));
            }
        }
        TrophyShape::Star => {
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.045, 0.0)), 0.010, 0.016, 0.09, 10);
            let cy = 0.145_f32;
            let hz = 0.011_f32;
            let mut ring = Vec::with_capacity(10);
            for i in 0..10 {
                let a = (i as f32 / 10.0) * std::f32::consts::TAU;
                let r = if i % 2 == 0 { 0.062 } else { 0.027 };
                ring.push((a.sin() * r, cy + a.cos() * r));
            }
            for (z, nz) in [(hz, 1.0_f32), (-hz, -1.0)] {
                let c = pos.len() as u32;
                pos.push([0.0, cy, z]);
                norm.push([0.0, 0.0, nz]);
                uv.push([0.5, 0.5]);
                for &(x, y) in &ring {
                    pos.push([x, y, z]);
                    norm.push([0.0, 0.0, nz]);
                    uv.push([0.5 + x * 6.0, 0.5 + (y - cy) * 6.0]);
                }
                for i in 0..10 {
                    let i0 = c + 1 + i as u32;
                    let i1 = c + 1 + ((i + 1) % 10) as u32;
                    if nz > 0.0 {
                        idx.extend_from_slice(&[c, i1, i0]);
                    } else {
                        idx.extend_from_slice(&[c, i0, i1]);
                    }
                }
            }
            for i in 0..10 {
                let (x0, y0) = ring[i];
                let (x1, y1) = ring[(i + 1) % 10];
                let sn = Vec3::new(y1 - y0, -(x1 - x0), 0.0).normalize_or_zero().to_array();
                let b = pos.len() as u32;
                for (p, uvv) in [
                    ([x0, y0, -hz], [0.0, 0.0]),
                    ([x1, y1, -hz], [1.0, 0.0]),
                    ([x1, y1, hz], [1.0, 1.0]),
                    ([x0, y0, hz], [0.0, 1.0]),
                ] {
                    pos.push(p);
                    norm.push(sn);
                    uv.push(uvv);
                }
                idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        }
        TrophyShape::Book => {
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.028, 0.0)), 0.013, 0.018, 0.056, 10);
            push_mesh_box(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.062, 0.0)), Vec3::new(0.010, 0.008, 0.050));
            for sx in [-1.0_f32, 1.0] {
                let xf = Mat4::from_translation(Vec3::new(sx * 0.036, 0.072, 0.0)) * Mat4::from_rotation_z(sx * 0.34);
                push_mesh_box(&mut pos, &mut norm, &mut uv, &mut idx, xf, Vec3::new(0.038, 0.006, 0.050));
            }
        }
        TrophyShape::Rocket => {
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.060, 0.0)), 0.022, 0.026, 0.11, 14);
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.140, 0.0)), 0.001, 0.023, 0.05, 14);
            for k in 0..3 {
                let a = (k as f32 / 3.0) * std::f32::consts::TAU;
                let xf = Mat4::from_rotation_y(a) * Mat4::from_translation(Vec3::new(0.0, 0.030, 0.030));
                push_mesh_box(&mut pos, &mut norm, &mut uv, &mut idx, xf, Vec3::new(0.004, 0.024, 0.016));
            }
        }
        TrophyShape::Medal => {
            for sx in [-1.0_f32, 1.0] {
                push_mesh_box(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(sx * 0.014, 0.135, -0.008)) * Mat4::from_rotation_z(-sx * 0.32), Vec3::new(0.009, 0.038, 0.004));
            }
            push_mesh_cyl(&mut pos, &mut norm, &mut uv, &mut idx, Mat4::from_translation(Vec3::new(0.0, 0.082, 0.0)) * Mat4::from_rotation_x(FRAC_PI_2), 0.038, 0.038, 0.012, 20);
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, norm);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(idx));
    mesh
}

#[derive(Component, Debug, Clone)]
pub struct TrophyCabinetSlot {
    pub index: usize,
    pub figurine: Entity,
    pub mat: Handle<StandardMaterial>,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct TrophyPlaque;

#[derive(Component, Debug, Clone)]
pub struct PhotostripSlot {
    pub index: usize,
    pub mat: Handle<StandardMaterial>,
}

fn draw_post_sign(fonts: &mut FontEngine) -> RgbaSurface {
    let mut c = Canvas2d::new(128, 48);
    c.fill(hex("#FFFFFF"));
    fonts.draw_text(
        &mut c,
        "POST",
        64.0,
        26.0,
        28.0,
        hex("#C8261B"),
        TextAlign::Center,
        Some(112.0),
        true,
        false,
    );
    c.into_surface()
}

fn draw_opening_plaque(fonts: &mut FontEngine) -> RgbaSurface {
    let mut c = Canvas2d::new(320, 192);
    c.linear_gradient_rect(
        0.0,
        0.0,
        320.0,
        192.0,
        (0.0, 0.0),
        (320.0, 192.0),
        &[(0.0, hex("#E9C46A")), (1.0, hex("#B98A2E"))],
    );
    c.stroke_rect(10.0, 10.0, 300.0, 172.0, 4.0, hex("#6E4F16"));
    fonts.draw_text(
        &mut c,
        "KHAI TRƯƠNG VĂN PHÒNG",
        160.0,
        58.0,
        18.0,
        hex("#4A3410"),
        TextAlign::Center,
        Some(280.0),
        true,
        false,
    );
    fonts.draw_text(
        &mut c,
        "AGENTS STATION",
        160.0,
        110.0,
        30.0,
        hex("#3B280A"),
        TextAlign::Center,
        Some(280.0),
        true,
        false,
    );
    fonts.draw_text(
        &mut c,
        "My Office",
        160.0,
        152.0,
        16.0,
        hex("#4A3410"),
        TextAlign::Center,
        Some(280.0),
        false,
        false,
    );
    c.into_surface()
}

fn decode_capped_thumbnail(path: &Path) -> Option<RgbaSurface> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let thumb = img
        .thumbnail(PHOTOSTRIP_THUMB_MAX_W, PHOTOSTRIP_THUMB_MAX_H)
        .to_rgba8();
    Some(RgbaSurface {
        width: thumb.width().max(1),
        height: thumb.height().max(1),
        rgba: thumb.into_raw(),
    })
}

/// Spawns all 6 workflow-life props: Postbox + Postman, Incident alarm light, Quota board,
/// Server-room Tests lamp board, Trophy cabinet + plaque, and up to 6 Whiteboard Photostrips.
pub fn spawn_workflow_life(
    commands: &mut Commands,
    pal: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
) {
    spawn_workflow_life_with_chibi(commands, pal, materials, images, fonts, spec, None);
}

/// Spawns all 6 workflow-life props, using a full articulated `ChibiRig` for the Postman
/// whenever `ChibiMeshCache` is available.
pub fn spawn_workflow_life_with_chibi(
    commands: &mut Commands,
    pal: &mut WorldPalette,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut FontEngine,
    spec: &LayoutSpec,
    chibi_cache: Option<&crate::chibi_meshes::ChibiMeshCache>,
) {
    let is_pro = spec.layout.is_pro();

    // 1. Commit Postbox + Postman (`post.js`)
    let (px, py, pz, pry) = if is_pro {
        (-3.53_f32, -0.15_f32, spec.door_z + 1.30, FRAC_PI_2)
    } else {
        (-7.90, 0.0, 0.25, FRAC_PI_2)
    };
    let pb_rot = Quat::from_rotation_y(pry);
    let pb_at = |lx: f32, ly: f32, lz: f32| Vec3::new(px, py, pz) + pb_rot * Vec3::new(lx, ly, lz);
    let post_red = pal.mat(materials, "#C8261B", 0.45, 0.15);
    let post_dark = pal.mat(materials, "#8E1A13", 0.5, 0.1);
    let slot_m = pal.matte(materials, "#1A1A1E");
    let brass_m = pal.mat(materials, "#B8912F", 0.35, 0.6);
    let letter_m = pal.matte(materials, "#FBFAF5");
    let post_sign_m = pal.textured_lit(images, materials, draw_post_sign(fonts), 0.5);

    spawn_box_rot(commands, pal, post_red.clone(), pb_at(0.0, 1.10, 0.10), Vec3::new(0.36, 0.44, 0.20), pb_rot);
    spawn_cyl_rot(commands, pal, post_dark.clone(), pb_at(0.0, 1.32, 0.10), 0.20, 0.36, pb_rot * Quat::from_rotation_z(FRAC_PI_2));
    spawn_box_rot(commands, pal, slot_m, pb_at(0.0, 1.24, 0.205), Vec3::new(0.22, 0.026, 0.02), pb_rot);
    spawn_box_rot(commands, pal, brass_m, pb_at(0.0, 0.80, 0.01), Vec3::new(0.38, 0.09, 0.015), pb_rot);

    // Hinged front door (`PostboxDoor`)
    let door_ent = commands
        .spawn((
            WorldEntity,
            PostboxDoor,
            Transform::from_translation(pb_at(-0.14, 1.00, 0.205)).with_rotation(pb_rot),
        ))
        .with_children(|p| {
            p.spawn((
                WorldEntity,
                Mesh3d(pal.unit_box.clone()),
                MeshMaterial3d(post_red),
                Transform::from_xyz(0.14, 0.0, 0.004).with_scale(Vec3::new(0.28, 0.22, 0.016)),
            ));
            p.spawn((
                WorldEntity,
                Mesh3d(pal.unit_plane.clone()),
                MeshMaterial3d(post_sign_m),
                Transform::from_xyz(0.14, 0.05, 0.014).with_scale(Vec3::new(0.15, 0.056, 1.0)),
            ));
        })
        .id();
    let _ = door_ent;

    // 3 letter tips sticking out of the slot (`PostboxLetterTip`)
    for (k, lx) in [-0.06_f32, 0.0, 0.06].into_iter().enumerate() {
        let tip = spawn_box_rot(
            commands,
            pal,
            letter_m.clone(),
            pb_at(lx, 1.262 + (k % 2) as f32 * 0.008, 0.205),
            Vec3::new(0.07, 0.05, 0.006),
            pb_rot * Quat::from_rotation_z((k as f32 - 1.0) * 0.12),
        );
        commands.entity(tip).insert((PostboxLetterTip(k), Visibility::Hidden));
    }

    // Postman actor in dark-green uniform + cap + sack (full ChibiRig when cache available; hidden until `on_push()`)
    let postman_pos = pb_at(0.0, 0.0, 0.62);
    if let Some(cache) = chibi_cache {
        let mut cfg = crate::chibi::ChibiConfig::for_agent("npc", "Bưu tá", 26);
        cfg.shirt = "#2F5D3A";
        cfg.pants = "#2B2F36";
        cfg.outfit = crate::chibi::OutfitKind::Shirt;
        cfg.accessory = Some("cap");
        cfg.look = crate::chibi::ChibiLook::Pixar;
        let pm_ent = crate::chibi::spawn_chibi(
            commands,
            cache,
            pal,
            materials,
            &cfg,
            Vec3::new(postman_pos.x, 0.0, postman_pos.z),
            pry + PI,
            crate::chibi::WorkerAnim::Walk,
            2.1,
            false,
        );
        commands.entity(pm_ent).insert((
            PostmanActor {
                home_pos: Vec3::new(postman_pos.x, 0.0, postman_pos.z),
            },
            crate::people::ChibiScale(1.0),
            crate::people::ManualChibiTransform,
            Visibility::Hidden,
        ));
    } else {
        let pm_shirt = pal.mat(materials, "#2F5D3A", 0.65, 0.0);
        let pm_pants = pal.matte(materials, "#2B2F36");
        let pm_skin = pal.mat(materials, "#EBC3A0", 0.55, 0.0);
        let pm_bag = pal.matte(materials, "#EFECE3");
        commands
            .spawn((
                WorldEntity,
                PostmanActor {
                    home_pos: Vec3::new(postman_pos.x, 0.0, postman_pos.z),
                },
                Transform::from_xyz(postman_pos.x, 0.0, postman_pos.z)
                    .with_rotation(Quat::from_rotation_y(pry + PI)),
                Visibility::Hidden,
            ))
            .with_children(|p| {
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_cyl.clone()),
                    MeshMaterial3d(pm_pants),
                    Transform::from_xyz(0.0, 0.28, 0.0).with_scale(Vec3::new(0.24, 0.56, 0.24)),
                ));
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_cyl.clone()),
                    MeshMaterial3d(pm_shirt.clone()),
                    Transform::from_xyz(0.0, 0.78, 0.0).with_scale(Vec3::new(0.32, 0.46, 0.26)),
                ));
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_sphere.clone()),
                    MeshMaterial3d(pm_skin),
                    Transform::from_xyz(0.0, 1.18, 0.0).with_scale(Vec3::splat(0.32)),
                ));
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_cyl.clone()),
                    MeshMaterial3d(pm_shirt),
                    Transform::from_xyz(0.0, 1.32, 0.0).with_scale(Vec3::new(0.34, 0.08, 0.36)),
                ));
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_sphere.clone()),
                    MeshMaterial3d(pm_bag),
                    Transform::from_xyz(0.24, 0.62, 0.06).with_scale(Vec3::new(0.22, 0.28, 0.20)),
                ));
            });
    }

    // 2. Incident Red Warning Strobe PointLight (`incidents.js:29,93`)
    commands.spawn((
        WorldEntity,
        IncidentAlarmLight,
        PointLight {
            color: Color::srgb(1.0, 0.16, 0.16),
            intensity: 0.0,
            range: 18.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(spec.center.x, 3.6, spec.center.y),
    ));

    // 3. Quota Break Countdown Board ("HẾT QUOTA", `quota.js:49-57`)
    let (qx, qy, qz, qry) = if is_pro {
        (11.15_f32, 3.00_f32, -7.91_f32, 0.0_f32)
    } else {
        (spec.clock[0] + 0.30, spec.clock[1] - 0.86, spec.clock[2] + 0.02, spec.clock[3])
    };
    let q_frame = pal.mat(materials, "#23262D", 0.45, 0.2);
    let q_mat = pal.textured_unlit(
        images,
        materials,
        draw_quota_board_live(fonts, "00:00:00", None, "Đang chờ giới hạn đặt lại...", false),
    );
    commands
        .spawn((
            WorldEntity,
            QuotaBoardRoot,
            QuotaBoardScreen {
                screen_mat: q_mat.clone(),
                last_sec: -1,
                last_blink: false,
            },
            Transform::from_xyz(qx, qy, qz)
                .with_rotation(Quat::from_rotation_y(qry))
                .with_scale(Vec3::new(1.0, 0.001, 1.0)),
            Visibility::Hidden,
        ))
        .with_children(|p| {
            p.spawn((
                WorldEntity,
                Mesh3d(pal.unit_box.clone()),
                MeshMaterial3d(q_frame),
                Transform::IDENTITY.with_scale(Vec3::new(1.32, 0.58, 0.05)),
            ));
            p.spawn((
                WorldEntity,
                Mesh3d(pal.unit_plane.clone()),
                MeshMaterial3d(q_mat),
                Transform::from_xyz(0.0, 0.0, 0.03).with_scale(Vec3::new(1.22, 0.48, 1.0)),
            ));
        });

    // 4. Server-Room Tests Lamp Board (`tests.js:91-110`: live empty/active redraw + flat LED discs)
    let (tx, ty, tz, try_ang, tw, has_stand) = if is_pro {
        (-5.05_f32, 1.55_f32, -2.62_f32, 0.35_f32, 1.50_f32, true)
    } else {
        (7.42, 1.75, -5.93, 0.0, 1.00, false)
    };
    let th = tw * (288.0 / 384.0);
    let tb_rot = Quat::from_rotation_y(try_ang);
    let tb_at = |lx: f32, ly: f32, lz: f32| Vec3::new(tx, 0.0, tz) + tb_rot * Vec3::new(lx, ly, lz);
    let frame_m = pal.mat(materials, "#1B1F26", 0.45, 0.3);
    let steel_m = pal.mat(materials, "#8E949C", 0.35, 0.6);
    let tests_mat = pal.textured_unlit_screen(images, materials, draw_tests_board_live(fonts, &[], "en"));

    spawn_box_rot(commands, pal, frame_m.clone(), tb_at(0.0, ty, 0.0), Vec3::new(tw + 0.08, th + 0.08, 0.05), tb_rot);
    if has_stand {
        for sx in [-1.0_f32, 1.0] {
            let post_h = ty - th * 0.5;
            spawn_cyl(commands, pal, steel_m.clone(), tb_at(sx * tw * 0.32, post_h * 0.5, -0.02), 0.05, post_h);
            spawn_box_rot(commands, pal, frame_m.clone(), tb_at(sx * tw * 0.32, 0.02, 0.02), Vec3::new(0.08, 0.04, 0.50), tb_rot);
        }
    }
    let scr_ent = spawn_quad(commands, pal, tests_mat.clone(), tb_at(0.0, ty, 0.027), Vec2::new(tw, th), tb_rot);
    commands.entity(scr_ent).insert(TestsBoardScreen {
        screen_mat: tests_mat,
        last_hash: 0,
    });

    // 8 independent per-row flat LED discs (`TestLampLed`: hidden when idle)
    let u = tw / 384.0;
    for row in 0..MAX_TEST_ROWS {
        let led_mat = pal.owned_emissive(materials, "#2E343D", 0.25);
        let lx = (26.0 - 192.0) * u;
        let ly = ty + (144.0 - (48.0 + row as f32 * 30.0 + 15.0)) * u;
        let disc_rot = tb_rot * Quat::from_rotation_x(FRAC_PI_2);
        let led = spawn_cyl_rot(commands, pal, led_mat.clone(), tb_at(lx, ly, 0.032), 24.0 * u, 0.004, disc_rot);
        commands.entity(led).insert((TestLampLed { row, mat: led_mat }, Visibility::Hidden));
    }

    // 5. Live Trophies Cabinet + Opening Plaque (`trophies.js:56-120`)
    let gold_m = pal.mat(materials, "#E9B949", 0.26, 0.82);
    let silver_m = pal.mat(materials, "#D3D8DF", 0.25, 0.82);
    let bronze_m = pal.mat(materials, "#C9885A", 0.28, 0.78);
    let base_wood = pal.mat(materials, "#2B2118", 0.5, 0.05);

    if is_pro {
        let cab_pos = Vec3::new(-7.74, 0.0, -7.30);
        let cab_rot = Quat::from_rotation_y(FRAC_PI_2);
        let cab_at = |lx: f32, ly: f32, lz: f32| cab_pos + cab_rot * Vec3::new(lx, ly, lz);
        let walnut = pal.mat(materials, "#4A3628", 0.5, 0.0);
        let cab_door_m = pal.mat(materials, "#5A4232", 0.55, 0.0);
        let cab_metal_m = pal.mat(materials, "#2B2F36", 0.35, 0.65);
        let back_m = pal.matte(materials, "#E9E2D6");
        let shelf_m = pal.glass(materials, "#CFE3EE", 0.35);
        let glass_m = pal.glass(materials, "#D8ECF7", 0.14);
        let led_strip_m = pal.owned_emissive(materials, "#EDE6D6", 0.0);
        if let Some(m) = materials.get_mut(&led_strip_m) {
            m.emissive = LinearRgba::BLACK;
        }

        // Lower cupboard + 2 doors + handles (`trophies.js:106-108`)
        spawn_box_rot(commands, pal, walnut.clone(), cab_at(0.0, 0.25, 0.0), Vec3::new(1.02, 0.50, 0.44), cab_rot);
        for sx in [-1.0_f32, 1.0] {
            spawn_box_rot(commands, pal, cab_door_m.clone(), cab_at(sx * 0.25, 0.26, 0.222), Vec3::new(0.48, 0.42, 0.012), cab_rot);
            spawn_box_rot(commands, pal, cab_metal_m.clone(), cab_at(sx * 0.04, 0.30, 0.235), Vec3::new(0.03, 0.12, 0.02), cab_rot);
        }
        // Cabinet frame sides, top, back, shelves, interior LED strip, glass door + center mullion (`trophies.js:109-117`)
        for sx in [-1.0_f32, 1.0] {
            spawn_box_rot(commands, pal, walnut.clone(), cab_at(sx * 0.49, 1.25, 0.0), Vec3::new(0.04, 1.50, 0.44), cab_rot);
        }
        spawn_box_rot(commands, pal, walnut.clone(), cab_at(0.0, 2.02, 0.0), Vec3::new(1.02, 0.06, 0.46), cab_rot);
        spawn_box_rot(commands, pal, back_m, cab_at(0.0, 1.25, -0.20), Vec3::new(0.96, 1.48, 0.02), cab_rot);
        for sy in [1.41_f32, 0.97] {
            spawn_box_rot(commands, pal, shelf_m.clone(), cab_at(0.0, sy, 0.0), Vec3::new(0.94, 0.02, 0.38), cab_rot);
        }
        let led_ent = spawn_box_rot(commands, pal, led_strip_m.clone(), cab_at(0.0, 1.97, 0.15), Vec3::new(0.90, 0.012, 0.03), cab_rot);
        commands.entity(led_ent).insert(crate::lights::NightOnlyBulb {
            material: led_strip_m,
            off_color: crate::palette::srgb_hex("#EDE6D6"),
            on_emissive: LinearRgba::new(2.2, 1.8, 1.25, 1.0),
        });
        spawn_box_rot(commands, pal, glass_m, cab_at(0.0, 1.25, 0.215), Vec3::new(0.94, 1.48, 0.01), cab_rot);
        spawn_box_rot(commands, pal, cab_metal_m, cab_at(0.0, 1.25, 0.222), Vec3::new(0.012, 1.48, 0.02), cab_rot);

        // 9 trophy figurine slots across 3 shelves (3 per shelf)
        let shelf_ys = [1.42_f32, 0.98, 0.54];
        for slot in 0..MAX_TROPHY_SLOTS {
            let lx = ((slot % 3) as f32 - 1.0) * 0.30;
            let sy = shelf_ys[slot / 3];
            let init_col = match slot % 3 {
                0 => "#E9B949",
                1 => "#D3D8DF",
                _ => "#C9885A",
            };
            let tm = pal.add_owned_material(
                materials,
                StandardMaterial {
                    base_color: crate::palette::srgb_hex(init_col),
                    metallic: 0.82,
                    perceptual_roughness: 0.26,
                    ..default()
                },
            );
            let init_mesh = pal.trophy_meshes[slot % 5].clone();
            let mut fig_entity = Entity::PLACEHOLDER;
            let slot_root = commands
                .spawn((
                    WorldEntity,
                    Transform::from_translation(cab_at(lx, sy, 0.01)).with_rotation(cab_rot),
                    Visibility::Hidden,
                ))
                .with_children(|p| {
                    p.spawn((
                        WorldEntity,
                        Mesh3d(pal.unit_box.clone()),
                        MeshMaterial3d(base_wood.clone()),
                        Transform::from_xyz(0.0, 0.036, 0.0).with_scale(Vec3::new(0.18, 0.072, 0.14)),
                    ));
                    fig_entity = p
                        .spawn((
                            WorldEntity,
                            Mesh3d(init_mesh),
                            MeshMaterial3d(tm.clone()),
                            Transform::from_xyz(0.0, 0.072, 0.0).with_scale(Vec3::splat(1.45)),
                        ))
                        .id();
                })
                .id();
            commands.entity(slot_root).insert(TrophyCabinetSlot {
                index: slot,
                figurine: fig_entity,
                mat: tm,
            });
        }

        // Brass opening plaque over the director's sofa (hidden until earned!)
        let plaque_m = pal.textured_lit(images, materials, draw_opening_plaque(fonts), 0.35);
        commands
            .spawn((
                WorldEntity,
                TrophyPlaque,
                Transform::from_xyz(-7.94, 1.62, -4.10).with_rotation(Quat::from_rotation_y(FRAC_PI_2)),
                Visibility::Hidden,
            ))
            .with_children(|p| {
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_box.clone()),
                    MeshMaterial3d(walnut),
                    Transform::from_xyz(0.0, 0.0, 0.018).with_scale(Vec3::new(0.62, 0.42, 0.035)),
                ));
                p.spawn((
                    WorldEntity,
                    Mesh3d(pal.unit_plane.clone()),
                    MeshMaterial3d(plaque_m),
                    Transform::from_xyz(0.0, 0.0, 0.038).with_scale(Vec3::new(0.50, 0.30, 1.0)),
                ));
            });
    } else {
        // Cozy: shelf trophies along `spec.shelf`
        let _ = (&gold_m, &silver_m, &bronze_m);
        let [sx, sz, _] = spec.shelf;
        for slot in 0..MAX_TROPHY_SLOTS.min(5) {
            let init_col = match slot % 3 {
                0 => "#E9B949",
                1 => "#D3D8DF",
                _ => "#C9885A",
            };
            let tm = pal.add_owned_material(
                materials,
                StandardMaterial {
                    base_color: crate::palette::srgb_hex(init_col),
                    metallic: 0.82,
                    perceptual_roughness: 0.26,
                    ..default()
                },
            );
            let mut fig_entity = Entity::PLACEHOLDER;
            let slot_root = commands
                .spawn((
                    WorldEntity,
                    Transform::from_xyz(sx - 0.7 + slot as f32 * 0.34, 2.31, sz),
                    Visibility::Hidden,
                ))
                .with_children(|p| {
                    fig_entity = p
                        .spawn((
                            WorldEntity,
                            Mesh3d(pal.trophy_meshes[slot % 5].clone()),
                            MeshMaterial3d(tm.clone()),
                            Transform::from_scale(Vec3::splat(1.45)),
                        ))
                        .id();
                })
                .id();
            commands.entity(slot_root).insert(TrophyCabinetSlot {
                index: slot,
                figurine: fig_entity,
                mat: tm,
            });
        }
    }

    // 6. Whiteboard Photostrips (up to 6 slots along lower-right of `spec.board`, `photostrips.js`)
    let [bx, by, bz, bry] = spec.board;
    let board_rot = Quat::from_rotation_y(bry);
    let default_strip = draw_photostrip(
        &PhotostripInput {
            tag: "v1.0.0".into(),
            day: "25/11".into(),
            seed: 2,
            people: vec![
                StripPerson { hair: hex("#3B2618"), skin: hex("#F5D0B5"), shirt: hex("#D97757") },
                StripPerson { hair: hex("#1E1E24"), skin: hex("#EBC3A0"), shirt: hex("#5F8FD8") },
                StripPerson { hair: hex("#5A3A2A"), skin: hex("#F7DAC4"), shirt: hex("#3E9B74") },
            ],
        },
        fonts,
    );
    let default_strip_mat = pal.textured_lit(images, materials, default_strip, 0.55);

    for slot in 0..MAX_PHOTOSTRIPS {
        let tilt = (((slot as i32 * 37) % 7) - 3) as f32 * 0.02;
        let local = Vec3::new(0.075 + slot as f32 * 0.0005, -0.575, -0.28 - slot as f32 * 0.205);
        let world_pos = Vec3::new(bx, by, bz) + board_rot * local;
        let rot = board_rot * Quat::from_rotation_y(FRAC_PI_2) * Quat::from_rotation_z(tilt);
        let slot_mat = if slot == 0 {
            default_strip_mat.clone()
        } else {
            // Dedicated owned material per dynamic slot so `sync_photostrips_from_shots_dir`
            // can swap base_color_texture independently and purge cleanly on unload.
            pal.owned_emissive(materials, "#FFFFFF", 0.0)
        };
        let ent = spawn_quad(commands, pal, slot_mat.clone(), world_pos, Vec2::new(0.14, 0.39), rot);
        let vis = if slot == 0 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        commands.entity(ent).insert((PhotostripSlot { index: slot, mat: slot_mat }, vis));
    }
}

/// Syncs up to `MAX_PHOTOSTRIPS` (6) thumbnails from `data/shots/` onto the whiteboard photostrip
/// slots using capped `RENDER_WORLD` images tracked in `WorldPalette`. Skips disk decode & GPU
/// upload completely when the directory signature `(path, mtime_ms, len)` is unchanged, and replaces
/// prior slot handles in-place so `Assets<Image>::len()` stays strictly bounded.
pub fn sync_photostrips_from_shots_dir(
    shots_dir: &Path,
    state: &mut PhotostripsState,
    pal: &mut WorldPalette,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    slots: &mut Query<(&PhotostripSlot, &mut Visibility)>,
) -> usize {
    let sig = compute_shots_signature(shots_dir);
    if !state.needs_sync && sig == state.last_sig {
        return state.slot_images.iter().filter(|h| h.is_some()).count();
    }

    state.loaded_paths = sig.iter().map(|(p, _, _)| p.clone()).collect();
    state.last_sig = sig;
    state.needs_sync = false;
    state.dirty = false;

    let mut loaded = 0usize;
    for i in 0..MAX_PHOTOSTRIPS {
        if let Some(path_str) = state.loaded_paths.get(i)
            && let Some(surf) = decode_capped_thumbnail(Path::new(path_str))
        {
            let handle = pal.replace_owned_image(images, state.slot_images[i].as_ref(), surf);
            state.slot_images[i] = Some(handle);
            loaded += 1;
        } else if let Some(old_h) = state.slot_images[i].take() {
            pal.remove_owned_image(images, &old_h);
        }
    }

    for (slot, mut vis) in slots.iter_mut() {
        if let Some(tex) = state.slot_images.get(slot.index).and_then(|h| h.as_ref()) {
            if let Some(mat) = materials.get_mut(&slot.mat) {
                mat.base_color = Color::WHITE;
                mat.base_color_texture = Some(tex.clone());
                mat.emissive = LinearRgba::BLACK;
                mat.perceptual_roughness = 0.55;
            }
            *vis = Visibility::Visible;
        } else {
            if let Some(mat) = materials.get_mut(&slot.mat) {
                mat.base_color_texture = None;
            }
            *vis = Visibility::Hidden;
        }
    }
    loaded
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct TrophySyncParams<'w, 's> {
    pub pal: Option<Res<'w, WorldPalette>>,
    pub trophies: Option<ResMut<'w, TrophiesShelfState>>,
    pub q_trophies: Query<
        'w,
        's,
        (&'static TrophyCabinetSlot, &'static mut Visibility),
        (
            Without<PostboxLetterTip>,
            Without<PostmanActor>,
            Without<QuotaBoardRoot>,
            Without<TrophyPlaque>,
        ),
    >,
    pub q_fig_mesh: Query<
        'w,
        's,
        &'static mut Mesh3d,
        (
            Without<TrophyCabinetSlot>,
            Without<PostboxLetterTip>,
            Without<PostmanActor>,
            Without<QuotaBoardRoot>,
            Without<TrophyPlaque>,
        ),
    >,
    pub q_plaque: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<TrophyPlaque>,
            Without<PostboxLetterTip>,
            Without<PostmanActor>,
            Without<QuotaBoardRoot>,
            Without<TrophyCabinetSlot>,
        ),
    >,
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct BoardLiveParams<'w, 's> {
    pub fonts: Option<ResMut<'w, SharedFontEngine>>,
    pub images: Option<ResMut<'w, Assets<Image>>>,
    pub sfx: Option<ResMut<'w, crate::audio::SfxEngine>>,
    pub q_quota_scr: Query<'w, 's, &'static mut QuotaBoardScreen>,
    pub q_tests_scr: Query<'w, 's, &'static mut TestsBoardScreen>,
    pub q_live_workers: Query<'w, 's, &'static crate::people::LiveSessionWorker>,
    pub q_preview_workers: Query<'w, 's, (), With<crate::people::PreviewCastWorker>>,
    pub q_lamps: Query<
        'w,
        's,
        (&'static TestLampLed, &'static mut Visibility),
        (
            Without<PostboxLetterTip>,
            Without<PostmanActor>,
            Without<QuotaBoardRoot>,
            Without<TrophyCabinetSlot>,
            Without<TrophyPlaque>,
        ),
    >,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_workflow_life_system(
    time: Res<Time>,
    mut postbox: Option<ResMut<PostboxState>>,
    mut incidents: Option<ResMut<IncidentState>>,
    mut quota: Option<ResMut<QuotaBoardState>>,
    mut tests: Option<ResMut<TestsBoardState>>,
    mut life: Option<ResMut<OfficeLifeState>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut q_door: Query<
        &mut Transform,
        (
            With<PostboxDoor>,
            Without<PostmanActor>,
            Without<QuotaBoardRoot>,
        ),
    >,
    mut q_tips: Query<
        (&PostboxLetterTip, &mut Visibility),
        (
            Without<PostmanActor>,
            Without<QuotaBoardRoot>,
            Without<TrophyCabinetSlot>,
            Without<TrophyPlaque>,
        ),
    >,
    mut q_postman: Query<
        (&PostmanActor, &mut Visibility, &mut Transform),
        (
            Without<PostboxDoor>,
            Without<QuotaBoardRoot>,
            Without<PostboxLetterTip>,
            Without<TrophyCabinetSlot>,
            Without<TrophyPlaque>,
        ),
    >,
    mut q_alarm: Query<&mut PointLight, With<IncidentAlarmLight>>,
    mut q_quota: Query<
        (&mut Visibility, &mut Transform),
        (
            With<QuotaBoardRoot>,
            Without<PostboxDoor>,
            Without<PostmanActor>,
            Without<PostboxLetterTip>,
            Without<TrophyCabinetSlot>,
            Without<TrophyPlaque>,
        ),
    >,
    mut boards: BoardLiveParams,
    mut trophy_sync: TrophySyncParams,
    mut prev_incident: Local<bool>,
) {
    let dt = time.delta_secs().clamp(0.0, 0.25);

    // 1. Postbox + Postman arrival on git push
    if let Some(pb) = postbox.as_deref_mut() {
        match pb.postman_stage {
            PostmanStage::Offstage => {
                if pb.push_due_secs > 0.0 {
                    pb.push_due_secs = (pb.push_due_secs - dt).max(0.0);
                    if pb.push_due_secs <= 0.0 {
                        if pb.in_box > 0 {
                            pb.postman_stage = PostmanStage::Arriving;
                            pb.stage_elapsed = 0.0;
                        }
                    }
                }
            }
            PostmanStage::Arriving => {
                pb.stage_elapsed += dt;
                if pb.stage_elapsed >= 2.0 {
                    pb.postman_stage = PostmanStage::Collecting;
                    pb.stage_elapsed = 0.0;
                }
            }
            PostmanStage::Collecting => {
                pb.stage_elapsed += dt;
                if pb.stage_elapsed >= 2.4 {
                    pb.in_box = 0;
                    pb.postman_stage = PostmanStage::Departing;
                    pb.stage_elapsed = 0.0;
                }
            }
            PostmanStage::Departing => {
                pb.stage_elapsed += dt;
                if pb.stage_elapsed >= 1.8 {
                    pb.postman_stage = PostmanStage::Offstage;
                    pb.stage_elapsed = 0.0;
                }
            }
        }

        let target_open = if pb.postman_stage == PostmanStage::Collecting {
            1.0
        } else {
            0.0
        };
        pb.door_open += (target_open - pb.door_open) * (dt * 6.0).min(1.0);
        for mut tf in &mut q_door {
            tf.rotation = Quat::from_rotation_y(FRAC_PI_2 - pb.door_open * 1.8);
        }

        let shown_tips = pb.in_box.min(3);
        for (tip, mut vis) in &mut q_tips {
            let want = if tip.0 < shown_tips {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
            if *vis != want {
                *vis = want;
            }
        }

        let postman_vis = if pb.postman_stage == PostmanStage::Offstage {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        for (pm, mut vis, mut tf) in &mut q_postman {
            if *vis != postman_vis {
                *vis = postman_vis;
            }
            let offset_x = match pb.postman_stage {
                PostmanStage::Arriving => (1.0 - (pb.stage_elapsed / 2.0).clamp(0.0, 1.0)) * 1.4,
                PostmanStage::Departing => (pb.stage_elapsed / 1.8).clamp(0.0, 1.0) * 1.4,
                _ => 0.0,
            };
            tf.translation = pm.home_pos + Vec3::new(offset_x, 0.0, 0.0);
        }
    }

    // 2. Incidents red warning strobe
    if let Some(inc) = incidents.as_deref_mut() {
        inc.sim_secs += dt;
        let active = inc.is_active();
        if active && !*prev_incident
            && let Some(eng) = boards.sfx.as_deref_mut()
        {
            eng.play_sfx(crate::audio::SfxKind::Siren);
        }
        *prev_incident = active;
        if let Some(l) = life.as_deref_mut() {
            l.incident_active = active;
        }
        let intensity = if active {
            (0.5 + 0.5 * (inc.sim_secs * 9.0).sin()) * 22_000.0
        } else {
            0.0
        };
        for mut pl in &mut q_alarm {
            pl.intensity = intensity;
        }
    }

    // 3. Quota break sign fold animation
    if let Some(q) = quota.as_deref_mut() {
        if q.exhausted && q.remaining_secs > 0.0 {
            q.remaining_secs = (q.remaining_secs - dt).max(0.0);
            if q.remaining_secs <= 0.0 {
                q.exhausted = false;
                if let Some(eng) = boards.sfx.as_deref_mut() {
                    eng.play_sfx(crate::audio::SfxKind::Bell);
                }
            }
        }
        let dir = if q.exhausted { 1.0 } else { -1.0 };
        q.fold = (q.fold + dir * dt * 3.0).clamp(0.0, 1.0);
        q.blink_on = ((time.elapsed_secs() * 1.6) as u32) % 2 == 0;
        let ease = 1.0 - (1.0 - q.fold).powi(3);
        let want_vis = if q.fold > 0.01 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        for (mut vis, mut tf) in &mut q_quota {
            if *vis != want_vis {
                *vis = want_vis;
            }
            tf.scale.y = ease.max(0.001);
        }
        let sec_now = q.remaining_secs.ceil() as i32;
        if q.exhausted {
            for mut qscr in &mut boards.q_quota_scr {
                if qscr.last_sec != sec_now || qscr.last_blink != q.blink_on {
                    let s = sec_now.max(0) as u32;
                    let hhmmss = format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60);
                    if let (Some(sf), Some(mats), Some(imgs)) = (
                        boards.fonts.as_deref_mut(),
                        materials.as_deref_mut(),
                        boards.images.as_deref_mut(),
                    ) {
                        let surf = draw_quota_board_live(
                            sf.get_or_init(),
                            &hhmmss,
                            None,
                            "Đang chờ giới hạn đặt lại...",
                            q.blink_on,
                        );
                        if WorldPalette::update_material_surface(&qscr.screen_mat, mats, imgs, surf) {
                            qscr.last_sec = sec_now;
                            qscr.last_blink = q.blink_on;
                        }
                    }
                }
            }
        }
    }

    // 4. Server-room Tests lamp board LEDs (amber blink / green / red / #2E343D idle) & live canvas
    if let Some(tb) = tests.as_deref_mut() {
        tb.sim_secs += dt;
        let t = tb.sim_secs;
        let mut hasher = DefaultHasher::new();
        let mut snaps: Vec<TestRowSnap> = Vec::new();

        let mut seated_live: Vec<&crate::people::LiveSessionWorker> =
            boards.q_live_workers.iter().collect();
        seated_live.sort_by_key(|w| w.desk_index);
        let preview_count = if seated_live.is_empty() {
            boards.q_preview_workers.iter().count().min(MAX_TEST_ROWS)
        } else {
            0
        };

        let active_rows = if !seated_live.is_empty() {
            seated_live.len().min(MAX_TEST_ROWS)
        } else if preview_count > 0 {
            preview_count
        } else {
            tb.rows
                .iter()
                .rposition(|r| r.status != TestRunStatus::Idle)
                .map(|i| i + 1)
                .unwrap_or(0)
        };

        active_rows.hash(&mut hasher);
        for row_idx in 0..active_rows {
            let row = tb.rows[row_idx];
            let label = if let Some(w) = seated_live.get(row_idx) {
                if w.name.trim().is_empty() {
                    format!("Desk {}", w.desk_index + 1)
                } else {
                    w.name.clone()
                }
            } else if preview_count > 0 {
                const PREVIEW_NAMES: [&str; 6] = [
                    "Claude Code",
                    "Codex",
                    "Antigravity",
                    "OpenCode",
                    "Dev 5",
                    "Dev 6",
                ];
                PREVIEW_NAMES[row_idx % PREVIEW_NAMES.len()].to_owned()
            } else {
                format!("Suite {}", row_idx + 1)
            };
            let agent_color = seated_live
                .get(row_idx)
                .map(|w| match w.agent.as_str() {
                    "codex" => "#4EC9B0",
                    "antigravity" => "#5E9BF0",
                    "opencode" => "#B585E0",
                    _ => "#D97757",
                })
                .unwrap_or("#D97757");
            (row_idx, row.status as u8, &label).hash(&mut hasher);
            snaps.push(TestRowSnap {
                name: label,
                passed: match row.status {
                    TestRunStatus::Pass => Some(true),
                    TestRunStatus::Fail => Some(false),
                    _ => None,
                },
                running: row.status == TestRunStatus::Running,
                runner: if row.status == TestRunStatus::Idle {
                    String::new()
                } else {
                    "cargo test".to_owned()
                },
                color_hex: match row.status {
                    TestRunStatus::Pass => "#3DDC84",
                    TestRunStatus::Fail => "#FF5F5F",
                    TestRunStatus::Running => "#F6D08A",
                    TestRunStatus::Idle => agent_color,
                }
                .to_owned(),
            });
        }
        let hash_val = hasher.finish();

        for mut tscr in &mut boards.q_tests_scr {
            if tscr.last_hash != hash_val
                && let (Some(sf), Some(mats), Some(imgs)) = (
                    boards.fonts.as_deref_mut(),
                    materials.as_deref_mut(),
                    boards.images.as_deref_mut(),
                )
            {
                let surf = draw_tests_board_live(sf.get_or_init(), &snaps, "en");
                if WorldPalette::update_material_surface(&tscr.screen_mat, mats, imgs, surf) {
                    tscr.last_hash = hash_val;
                }
            }
        }

        for (led, mut vis) in &mut boards.q_lamps {
            let row = tb.rows[led.row.min(MAX_TEST_ROWS - 1)];
            let want_vis = if led.row < active_rows {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != want_vis {
                *vis = want_vis;
            }
            if let Some(mats) = materials.as_deref_mut()
                && let Some(m) = mats.get_mut(&led.mat)
            {
                m.base_color = match row.status {
                    TestRunStatus::Idle => crate::palette::srgb_hex("#2E343D"),
                    TestRunStatus::Running => crate::palette::srgb_hex("#F6D08A"),
                    TestRunStatus::Pass => crate::palette::srgb_hex("#3DDC84"),
                    TestRunStatus::Fail => crate::palette::srgb_hex("#FF5F5F"),
                };
                m.emissive = match row.status {
                    TestRunStatus::Idle => LinearRgba::new(0.05, 0.06, 0.08, 1.0),
                    TestRunStatus::Running => {
                        if (t * 7.0).sin() > 0.0 {
                            LinearRgba::new(2.2, 1.5, 0.35, 1.0)
                        } else {
                            LinearRgba::new(0.45, 0.30, 0.08, 1.0)
                        }
                    }
                    TestRunStatus::Pass => {
                        let fade = ((t - row.updated_at - (TEST_LAMP_FADE_SECS - 30.0)) / 30.0).clamp(0.0, 1.0);
                        LinearRgba::new(
                            0.25 * (1.0 - fade) + 0.08 * fade,
                            2.1 * (1.0 - fade) + 0.09 * fade,
                            0.65 * (1.0 - fade) + 0.11 * fade,
                            1.0,
                        )
                    }
                    TestRunStatus::Fail => {
                        let fade = ((t - row.updated_at - (TEST_LAMP_FADE_SECS - 30.0)) / 30.0).clamp(0.0, 1.0);
                        LinearRgba::new(
                            2.3 * (1.0 - fade) + 0.08 * fade,
                            0.32 * (1.0 - fade) + 0.09 * fade,
                            0.32 * (1.0 - fade) + 0.11 * fade,
                            1.0,
                        )
                    }
                };
            }
        }
    }

    // 5. Live Trophies shelf visibility sync
    let trophy_meshes = trophy_sync.pal.as_deref().map(|p| p.trophy_meshes.clone());
    if let Some(tr) = trophy_sync.trophies.as_deref_mut() {
        let count = tr.entries.len();
        if let Some(l) = life.as_deref_mut() {
            l.earned_trophies = count;
        }
        if count > tr.last_celebrated_count {
            if tr.last_celebrated_count > 0
                && let Some(eng) = boards.sfx.as_deref_mut()
            {
                eng.play_sfx(crate::audio::SfxKind::Clap);
            }
            tr.last_celebrated_count = count;
        }
        if tr.dirty {
            tr.dirty = false;
            for (slot, mut vis) in &mut trophy_sync.q_trophies {
                let want = if slot.index < count {
                    if let Some(entry) = tr.entries.get(slot.index) {
                        if let Some(ref meshes) = trophy_meshes {
                            let shape = trophy_shape_for_kind(entry.kind) as usize;
                            if let Ok(mut mesh3d) = trophy_sync.q_fig_mesh.get_mut(slot.figurine) {
                                mesh3d.0 = meshes[shape].clone();
                            }
                        }
                        if let Some(mats) = materials.as_deref_mut()
                            && let Some(m) = mats.get_mut(&slot.mat)
                        {
                            m.base_color = match entry.tier {
                                3 => crate::palette::srgb_hex("#E9B949"),
                                2 => crate::palette::srgb_hex("#D3D8DF"),
                                _ => crate::palette::srgb_hex("#C9885A"),
                            };
                        }
                    }
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                };
                if *vis != want {
                    *vis = want;
                }
            }
            let plaque_vis = if tr.has_plaque || count > 0 {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
            for mut vis in &mut trophy_sync.q_plaque {
                if *vis != plaque_vis {
                    *vis = plaque_vis;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::OfficeLayout;
    use bevy::asset::RenderAssetUsages;
    use std::path::PathBuf;

    #[test]
    fn workflow_life_postbox_incidents_quota_tests_trophies_and_photostrips_cap_work_with_zero_leaks() {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let tmp = tempfile::tempdir().unwrap();

        // 1. Trophies from data/totals.json
        let totals_path = tmp.path().join("totals.json");
        std::fs::write(
            &totals_path,
            r#"{"since":1700000000000,"live":{"prompts":1200,"deploy":12},"earned":{"open":1700000000000,"p100":1,"p1k":2,"d1":3,"d10":4}}"#,
        )
        .unwrap();
        let mut trophies = TrophiesShelfState::default();
        let loaded_trophies = trophies.load_from_totals_json(&totals_path);
        assert_eq!(loaded_trophies, 2, "highest tier per milestone kind: prompts(silver) + deploy(silver)");
        assert!(trophies.has_plaque);

        // 2. Photostrips from data/shots/ (safe when missing, capped at <= 6)
        let missing_dir = tmp.path().join("no_shots");
        let mut strips = PhotostripsState::default();
        assert_eq!(strips.scan_shots_dir(&missing_dir), 0);

        let shots_dir = tmp.path().join("shots");
        std::fs::create_dir_all(&shots_dir).unwrap();
        let img = image::RgbaImage::from_pixel(320, 480, image::Rgba([230, 80, 120, 255]));
        for i in 0..9 {
            img.save(shots_dir.join(format!("shot-{i:02}.png"))).unwrap();
        }
        assert_eq!(strips.scan_shots_dir(&shots_dir), MAX_PHOTOSTRIPS);
        assert!(strips.loaded_paths.len() <= MAX_PHOTOSTRIPS);

        // 3. ECS systems: Postbox, Incidents, Quota, Tests Board, Trophies, Photostrips
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .insert_resource(Assets::<Image>::default())
            .insert_resource(PostboxState::default())
            .insert_resource(IncidentState::default())
            .insert_resource(QuotaBoardState::default())
            .insert_resource(TestsBoardState::default())
            .insert_resource(trophies)
            .insert_resource(strips)
            .insert_resource(OfficeLifeState::default())
            .add_systems(Update, update_workflow_life_system);

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    let mut pal = WorldPalette::new(&mut meshes);
                    let mut cmds = world.commands();
                    spawn_workflow_life(&mut cmds, &mut pal, &mut mats, &mut imgs, &mut fonts, &spec);
                    world.insert_resource(pal);
                });
            });
        });
        app.world_mut().flush();

        // Sync photostrips from shots dir into 3D slots
        let synced_strips = app.world_mut().resource_scope(|world, mut pal: Mut<WorldPalette>| {
            world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut st: Mut<PhotostripsState>| {
                        let mut q = world.query::<(&PhotostripSlot, &mut Visibility)>();
                        // Use a one-shot system via direct world query iteration
                        let mut loaded = 0usize;
                        let count = st.scan_shots_dir(&shots_dir);
                        st.dirty = false;
                        if count > 0 {
                            let mut handles = Vec::new();
                            for p in &st.loaded_paths {
                                if let Some(surf) = decode_capped_thumbnail(Path::new(p)) {
                                    assert!(surf.width <= PHOTOSTRIP_THUMB_MAX_W);
                                    assert!(surf.height <= PHOTOSTRIP_THUMB_MAX_H);
                                    handles.push(pal.upload_surface(&mut imgs, surf));
                                }
                            }
                            loaded = handles.len().min(MAX_PHOTOSTRIPS);
                            for (slot, mut vis) in q.iter_mut(world) {
                                if slot.index < loaded {
                                    if let Some(m) = mats.get_mut(&slot.mat) {
                                        m.base_color_texture = Some(handles[slot.index].clone());
                                    }
                                    *vis = Visibility::Visible;
                                } else {
                                    *vis = Visibility::Hidden;
                                }
                            }
                        }
                        loaded
                    })
                })
            })
        });
        assert_eq!(synced_strips, MAX_PHOTOSTRIPS);

        // Postbox commit + push
        {
            let mut pb = app.world_mut().resource_mut::<PostboxState>();
            pb.on_commit();
            pb.on_commit();
            pb.on_push();
            assert_eq!(pb.in_box, 2);
        }
        // Incidents: 3 failures trigger red warning strobe
        {
            let mut inc = app.world_mut().resource_mut::<IncidentState>();
            inc.record_failure();
            inc.record_failure();
            assert!(!inc.is_active());
            inc.record_failure();
            assert!(inc.is_active());
        }
        // Quota break sign + Tests lamp board
        app.world_mut().resource_mut::<QuotaBoardState>().set_exhausted(true, 1800.0);
        {
            let mut tb = app.world_mut().resource_mut::<TestsBoardState>();
            tb.set_row(0, TestRunStatus::Running);
            tb.set_row(1, TestRunStatus::Pass);
            tb.set_row(2, TestRunStatus::Fail);
        }

        // Advance simulation -> alarm pulses, quota unfolds, postman collects & empties postbox
        for _ in 0..50 {
            app.world_mut()
                .resource_mut::<Time<()>>()
                .advance_by(std::time::Duration::from_millis(250));
            app.update();
        }
        assert!(app.world().resource::<OfficeLifeState>().incident_active);
        assert!(app.world().resource::<QuotaBoardState>().fold > 0.9);
        assert_eq!(app.world().resource::<PostboxState>().in_box, 0);

        // Verify all uploaded images use RENDER_WORLD
        for (_, img) in app.world().resource::<Assets<Image>>().iter() {
            assert_eq!(img.asset_usage, RenderAssetUsages::RENDER_WORLD);
        }

        // Zero-leak purge check
        let ents: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<WorldEntity>>().iter(app.world()).collect();
        for e in ents {
            app.world_mut().despawn(e);
        }
        let mut pal = app.world_mut().remove_resource::<WorldPalette>().unwrap();
        app.world_mut().resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|_world, mut imgs: Mut<Assets<Image>>| {
                    pal.purge_all(&mut meshes, &mut mats, &mut imgs);
                });
            });
        });
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 0);
        assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);
    }

    #[test]
    fn sync_photostrips_from_shots_dir_skips_unchanged_replaces_in_place_and_unloads_zero_leaks() {
        use crate::{BackdropAssets, ChibiMeshCache, OfficeIbl, unload_full_office_world};
        use bevy::ecs::system::SystemState;

        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let tmp = tempfile::tempdir().unwrap();
        let shots_dir = tmp.path().join("shots");
        std::fs::create_dir_all(&shots_dir).unwrap();

        let img_a = image::RgbaImage::from_pixel(160, 240, image::Rgba([200, 90, 90, 255]));
        for i in 0..4 {
            img_a.save(shots_dir.join(format!("shot-{i:02}.png"))).unwrap();
        }

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(PhotostripsState::default());

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    let mut pal = WorldPalette::new(&mut meshes);
                    let mut cmds = world.commands();
                    spawn_workflow_life(&mut cmds, &mut pal, &mut mats, &mut imgs, &mut fonts, &spec);
                    world.insert_resource(pal);
                });
            });
        });
        world.flush();

        let base_imgs = world.resource::<Assets<Image>>().len();

        let run_sync = |world: &mut World, dir: &Path| -> usize {
            let mut ss: SystemState<(
                ResMut<PhotostripsState>,
                ResMut<WorldPalette>,
                ResMut<Assets<Image>>,
                ResMut<Assets<StandardMaterial>>,
                Query<(&PhotostripSlot, &mut Visibility)>,
            )> = SystemState::new(world);
            let (mut st, mut pal, mut imgs, mut mats, mut q) = ss.get_mut(world);
            sync_photostrips_from_shots_dir(dir, &mut st, &mut pal, &mut imgs, &mut mats, &mut q)
        };

        // 1. First sync loads 4 thumbnails
        assert_eq!(run_sync(&mut world, &shots_dir), 4);
        let after_first = world.resource::<Assets<Image>>().len();
        assert_eq!(after_first, base_imgs + 4);

        // 2. Repeated sync with unchanged files must NOT allocate new Images
        for _ in 0..5 {
            assert_eq!(run_sync(&mut world, &shots_dir), 4);
        }
        assert_eq!(
            world.resource::<Assets<Image>>().len(),
            after_first,
            "unchanged repeated syncs must not leak or grow Assets<Image>"
        );

        // 3. Modify existing PNG (different dimensions/bytes -> different len) + add 2 more (total 6)
        let img_b = image::RgbaImage::from_pixel(180, 260, image::Rgba([40, 180, 120, 255]));
        img_b.save(shots_dir.join("shot-00.png")).unwrap();
        img_b.save(shots_dir.join("shot-04.png")).unwrap();
        img_b.save(shots_dir.join("shot-05.png")).unwrap();
        assert_eq!(run_sync(&mut world, &shots_dir), 6);
        let after_six = world.resource::<Assets<Image>>().len();
        assert_eq!(
            after_six,
            base_imgs + 6,
            "modifying & expanding photostrips must replace old handles in-place without leaking"
        );

        // 4. Modify all 6 again -> Assets<Image>::len() MUST stay strictly bounded at base_imgs + 6
        let img_c = image::RgbaImage::from_pixel(200, 280, image::Rgba([60, 90, 220, 255]));
        for i in 0..6 {
            img_c.save(shots_dir.join(format!("shot-{i:02}.png"))).unwrap();
        }
        assert_eq!(run_sync(&mut world, &shots_dir), 6);
        assert_eq!(
            world.resource::<Assets<Image>>().len(),
            base_imgs + 6,
            "Assets<Image> must stay strictly bounded across repeated modified refreshes"
        );

        // 5. Full unload via unload_full_office_world must reach 0 Images / Meshes / Materials
        let ents: Vec<Entity> = world
            .query_filtered::<Entity, With<WorldEntity>>()
            .iter(&world)
            .collect();
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    let mut pal = world.remove_resource::<WorldPalette>();
                    let mut ba = world.remove_resource::<BackdropAssets>();
                    let ibl = world.remove_resource::<OfficeIbl>();
                    let cm = world.remove_resource::<ChibiMeshCache>();
                    let mut cmds = world.commands();
                    unload_full_office_world(
                        &mut cmds,
                        ents,
                        pal.as_mut(),
                        ba.as_mut(),
                        ibl.as_ref(),
                        cm.as_ref(),
                        &mut meshes,
                        &mut mats,
                        &mut imgs,
                    );
                });
            });
        });
        world.flush();
        assert_eq!(world.resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 0);
        assert_eq!(world.resource::<Assets<Image>>().len(), 0);
    }

    #[test]
    fn tests_board_renders_all_seated_sessions_and_idle_lamps() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .insert_resource(SharedFontEngine::new(std::path::PathBuf::new()))
            .insert_resource(TestsBoardState::default())
            .add_systems(Update, update_workflow_life_system);

        {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let pal = WorldPalette::new(&mut meshes);
            app.world_mut().insert_resource(pal);
        }
        let spec = crate::layout::LayoutSpec::for_layout(crate::layout::OfficeLayout::Pro);
        app.world_mut().resource_scope(|world, mut pal: Mut<WorldPalette>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut sf: Mut<SharedFontEngine>| {
                        let mut cmds = world.commands();
                        spawn_workflow_life(
                            &mut cmds,
                            &mut pal,
                            &mut mats,
                            &mut imgs,
                            sf.get_or_init(),
                            &spec,
                        );
                    });
                });
            });
        });
        // Spawn 2 seated LiveSessionWorkers (both idle in TestsBoardState)
        app.world_mut().spawn(crate::people::LiveSessionWorker {
            session_id: "s1".into(),
            agent: "claude".into(),
            name: "Claude".into(),
            desk_index: 0,
            status: "work".into(),
            tool_label: None,
            git_dirty: 0,
        });
        app.world_mut().spawn(crate::people::LiveSessionWorker {
            session_id: "s2".into(),
            agent: "codex".into(),
            name: "Codex".into(),
            desk_index: 1,
            status: "rest".into(),
            tool_label: None,
            git_dirty: 0,
        });
        app.update();
        app.update();

        let mut visible_leds = 0usize;
        let mut hidden_leds = 0usize;
        for (led, vis) in app.world_mut().query::<(&TestLampLed, &Visibility)>().iter(app.world()) {
            if led.row < 2 {
                assert_eq!(
                    *vis,
                    Visibility::Inherited,
                    "seated session row {} must show its #2E343D idle LED lamp",
                    led.row
                );
                visible_leds += 1;
            } else if *vis == Visibility::Hidden {
                hidden_leds += 1;
            }
        }
        assert_eq!(visible_leds, 2);
        assert_eq!(hidden_leds, MAX_TEST_ROWS - 2);
        let scr = app
            .world_mut()
            .query::<&TestsBoardScreen>()
            .single(app.world())
            .unwrap();
        assert_ne!(scr.last_hash, 0, "TestsBoard must redraw for seated idle sessions");
    }

    #[test]
    fn cozy_trophy_unlock_updates_figurine_mesh() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .insert_resource(SharedFontEngine::new(std::path::PathBuf::new()))
            .insert_resource(TrophiesShelfState::default())
            .add_systems(Update, update_workflow_life_system);

        {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let pal = WorldPalette::new(&mut meshes);
            app.world_mut().insert_resource(pal);
        }
        let spec = crate::layout::LayoutSpec::for_layout(crate::layout::OfficeLayout::Cozy);
        app.world_mut().resource_scope(|world, mut pal: Mut<WorldPalette>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut sf: Mut<SharedFontEngine>| {
                        let mut cmds = world.commands();
                        spawn_workflow_life(
                            &mut cmds,
                            &mut pal,
                            &mut mats,
                            &mut imgs,
                            sf.get_or_init(),
                            &spec,
                        );
                    });
                });
            });
        });

        app.update();
        {
            let mut tr = app.world_mut().resource_mut::<TrophiesShelfState>();
            tr.entries.push(TrophyEntry {
                kind: "rocket",
                tier: 3,
            });
            tr.dirty = true;
        }
        app.update();

        let rocket_mesh = app
            .world()
            .resource::<WorldPalette>()
            .trophy_meshes[TrophyShape::Rocket as usize]
            .clone();
        let slot0 = app
            .world_mut()
            .query::<&TrophyCabinetSlot>()
            .iter(app.world())
            .find(|s| s.index == 0)
            .expect("cozy slot 0 must exist")
            .clone();
        let fig_mesh = app
            .world()
            .entity(slot0.figurine)
            .get::<Mesh3d>()
            .expect("cozy figurine must hold Mesh3d");
        assert_eq!(
            fig_mesh.0, rocket_mesh,
            "cozy trophy unlock must mutate figurine Mesh3d via q_fig_mesh"
        );
    }

    #[test]
    fn sync_photostrips_clears_slots_when_directory_empties() {
        use bevy::ecs::system::SystemState;

        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let tmp = tempfile::tempdir().unwrap();
        let shots_dir = tmp.path().join("shots");
        std::fs::create_dir_all(&shots_dir).unwrap();
        image::RgbaImage::from_pixel(160, 240, image::Rgba([200, 90, 90, 255]))
            .save(shots_dir.join("shot-00.png"))
            .unwrap();

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(PhotostripsState::default());

        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    let mut pal = WorldPalette::new(&mut meshes);
                    let mut cmds = world.commands();
                    spawn_workflow_life(&mut cmds, &mut pal, &mut mats, &mut imgs, &mut fonts, &spec);
                    world.insert_resource(pal);
                });
            });
        });
        world.flush();

        let mut ss: SystemState<(
            ResMut<PhotostripsState>,
            ResMut<WorldPalette>,
            ResMut<Assets<Image>>,
            ResMut<Assets<StandardMaterial>>,
            Query<(&PhotostripSlot, &mut Visibility)>,
        )> = SystemState::new(&mut world);
        {
            let (mut st, mut pal, mut imgs, mut mats, mut q) = ss.get_mut(&mut world);
            assert_eq!(sync_photostrips_from_shots_dir(&shots_dir, &mut st, &mut pal, &mut imgs, &mut mats, &mut q), 1);
        }
        std::fs::remove_file(shots_dir.join("shot-00.png")).unwrap();
        {
            let (mut st, mut pal, mut imgs, mut mats, mut q) = ss.get_mut(&mut world);
            assert_eq!(sync_photostrips_from_shots_dir(&shots_dir, &mut st, &mut pal, &mut imgs, &mut mats, &mut q), 0);
        }
        let states: Vec<_> = world
            .query::<(&PhotostripSlot, &Visibility)>()
            .iter(&world)
            .map(|(slot, vis)| (slot.index, slot.mat.clone(), *vis))
            .collect();
        let mats = world.resource::<Assets<StandardMaterial>>();
        for (idx, mat, vis) in states {
            assert_eq!(vis, Visibility::Hidden, "slot {idx} must hide when shots_dir becomes empty");
            let m = mats.get(&mat).unwrap();
            assert!(m.base_color_texture.is_none(), "slot {idx} must clear base_color_texture when empty");
        }
    }
}
