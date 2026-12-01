//! Remaining 8 Vietnamese street life modules: *CSGT* checkpoint (`street-csgt`), morning
//! *xôi/bánh cuốn* (`street-morning`), *xe ôm*/hammock (`street-corner`), barber/tire-repair
//! (`street-repair`), lunar votive bins (`street-lunar`), *công viên dưỡng sinh/đá cầu/cờ tướng*
//! (`street-park`), evening *quán nhậu* (`street-nhau`), and weekend *rạp cưới* (`street-wedding`).

use crate::audio::{SfxEngine, SfxKind};
use crate::backdrops::{BackdropAssets, BackdropEntity};
use crate::life::OfficeLifeState;
use crate::palette::WorldEntity;
use crate::street::city_grid::{CityGridData, STREET_W, ShopDir};
use crate::street::traffic::CityVehicle;
use crate::street::{GY, LAWN_Y, PAVE_Y, SpotFinder, SpotFrame, StreetMeshBuilder, spawn_backdrop_uv_quad};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use chrono::{Datelike, NaiveDate, Timelike, Weekday};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VignetteKind {
    HanoiLezSign,
    StreetWedding,
    MorningXoi,
    QuanNhau,
    LunarVotive,
    ParkDuongSinh,
    ParkBadminton,
    ParkDaCau,
    ParkKids,
    ParkCoTuong,
    CsgtCheckpoint,
    Pickleball,
    PhotoStudio,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct ScheduledVignette {
    pub kind: VignetteKind,
}

#[derive(Resource, Debug, Clone, Copy)]
pub struct StreetClockOverride {
    pub hour: f32,
    pub weekday: Weekday,
    pub is_lunar_1_or_15: bool,
}

impl Default for StreetClockOverride {
    fn default() -> Self {
        let now = chrono::Local::now();
        Self {
            hour: now.hour() as f32 + now.minute() as f32 / 60.0,
            weekday: now.weekday(),
            is_lunar_1_or_15: is_vn_lunar_1_or_15(now.date_naive()),
        }
    }
}

pub struct VignetteSchedule;

impl VignetteSchedule {
    pub fn is_active(
        kind: VignetteKind,
        hour: f32,
        weekday: Weekday,
        is_lunar_1_or_15: bool,
        city: &str,
    ) -> bool {
        Self::is_active_with_weather(kind, hour, weekday, is_lunar_1_or_15, city, false)
    }

    pub fn is_active_with_weather(
        kind: VignetteKind,
        hour: f32,
        weekday: Weekday,
        is_lunar_1_or_15: bool,
        city: &str,
        raining: bool,
    ) -> bool {
        match kind {
            VignetteKind::HanoiLezSign => {
                city.eq_ignore_ascii_case("hn") || city.eq_ignore_ascii_case("hanoi")
            }
            VignetteKind::StreetWedding => {
                matches!(weekday, Weekday::Sat | Weekday::Sun) && (6.0..=22.5).contains(&hour)
            }
            VignetteKind::MorningXoi => !raining && (5.5..=8.5).contains(&hour),
            VignetteKind::QuanNhau => !raining && (16.5..=23.0).contains(&hour),
            VignetteKind::LunarVotive => {
                !raining
                    && is_lunar_1_or_15
                    && ((7.5..=9.0).contains(&hour) || (17.5..=19.0).contains(&hour))
            }
            VignetteKind::ParkDuongSinh => !raining && (5.0..=7.5).contains(&hour),
            VignetteKind::ParkBadminton => {
                !raining && ((6.0..=8.5).contains(&hour) || (16.3..=19.0).contains(&hour))
            }
            VignetteKind::ParkDaCau => !raining && (16.0..=19.5).contains(&hour),
            VignetteKind::ParkKids => !raining && (15.5..=19.5).contains(&hour),
            VignetteKind::ParkCoTuong => {
                !raining && ((7.0..=11.5).contains(&hour) || (14.0..=21.5).contains(&hour))
            }
            VignetteKind::CsgtCheckpoint => {
                !raining
                    && ((7.0..=10.0).contains(&hour)
                        || (16.0..=20.0).contains(&hour)
                        || (21.0..=23.5).contains(&hour))
            }
            VignetteKind::Pickleball => {
                !raining && ((6.0..=9.0).contains(&hour) || (16.0..=22.0).contains(&hour))
            }
            VignetteKind::PhotoStudio => (9.0..=22.0).contains(&hour),
        }
    }
}

fn jd_from_gregorian(day: i32, month: i32, year: i32) -> i64 {
    let a = (14 - month) / 12;
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    (day + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045) as i64
}

/// Ho Ngoc Duc astronomical Vietnamese new-moon day index in `UTC+7` (`vn-lunar.js`).
fn vn_new_moon_day(k: i32) -> i64 {
    let kf = k as f64;
    let t = kf / 1236.85;
    let t2 = t * t;
    let t3 = t2 * t;
    let dr = std::f64::consts::PI / 180.0;
    let mut jd1 = 2_415_020.759_33 + 29.530_588_68 * kf + 0.000_117_8 * t2 - 0.000_000_155 * t3;
    jd1 += 0.000_33 * ((166.56 + 132.87 * t - 0.009_173 * t2) * dr).sin();
    let m = 359.224_2 + 29.105_356_08 * kf - 0.000_033_3 * t2 - 0.000_003_47 * t3;
    let mpr = 306.025_3 + 385.816_918_06 * kf + 0.010_730_6 * t2 + 0.000_012_36 * t3;
    let f = 21.296_4 + 390.670_506_46 * kf - 0.001_652_8 * t2 - 0.000_002_39 * t3;
    let c1 = (0.1734 - 0.000_393 * t) * (m * dr).sin()
        + 0.0021 * (2.0 * dr * m).sin()
        - 0.4068 * (mpr * dr).sin()
        + 0.0161 * (dr * 2.0 * mpr).sin()
        - 0.0004 * (dr * 3.0 * mpr).sin()
        + 0.0104 * (dr * 2.0 * f).sin()
        - 0.0051 * (dr * (m + mpr)).sin()
        - 0.0074 * (dr * (m - mpr)).sin()
        + 0.0004 * (dr * (2.0 * f + m)).sin()
        - 0.0004 * (dr * (2.0 * f - m)).sin()
        - 0.0006 * (dr * (2.0 * f + mpr)).sin()
        + 0.0010 * (dr * (2.0 * f - mpr)).sin()
        + 0.0005 * (dr * (2.0 * mpr + m)).sin();
    let deltat = if t < -11.0 {
        0.001 + 0.000_839 * t + 0.000_226_1 * t2 - 0.000_008_45 * t3 - 0.000_000_081 * t * t3
    } else {
        -0.000_278 + 0.000_265 * t + 0.000_262 * t2
    };
    let jd_new = jd1 + c1 - deltat;
    (jd_new + 0.5 + 7.0 / 24.0).floor() as i64
}

/// Returns the Vietnamese lunar day of the month (`1..=30`) in `UTC+7` using Ho Ngoc Duc's method.
pub fn vn_lunar_day(date: NaiveDate) -> u8 {
    let jd = jd_from_gregorian(date.day() as i32, date.month() as i32, date.year());
    let mut k = ((jd as f64 - 2_415_021.076_998_695) / 29.530_588_853).floor() as i32;
    let mut month_start = vn_new_moon_day(k);
    if month_start > jd {
        k -= 1;
        month_start = vn_new_moon_day(k);
    } else {
        let next_start = vn_new_moon_day(k + 1);
        if next_start <= jd {
            month_start = next_start;
        }
    }
    ((jd - month_start + 1).clamp(1, 30)) as u8
}

pub fn is_vn_lunar_1_or_15(date: NaiveDate) -> bool {
    matches!(vn_lunar_day(date), 1 | 15)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CsgtStep {
    #[default]
    IdleScan,
    SignalPullOver,
    RiderSlows,
    SaluteExplain,
    BreathalyzerTest,
    WriteBienBan,
    SignOrImpound,
    ReleaseResume,
}

impl CsgtStep {
    pub const ALL: [CsgtStep; 8] = [
        Self::IdleScan,
        Self::SignalPullOver,
        Self::RiderSlows,
        Self::SaluteExplain,
        Self::BreathalyzerTest,
        Self::WriteBienBan,
        Self::SignOrImpound,
        Self::ReleaseResume,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::IdleScan => Self::SignalPullOver,
            Self::SignalPullOver => Self::RiderSlows,
            Self::RiderSlows => Self::SaluteExplain,
            Self::SaluteExplain => Self::BreathalyzerTest,
            Self::BreathalyzerTest => Self::WriteBienBan,
            Self::WriteBienBan => Self::SignOrImpound,
            Self::SignOrImpound => Self::ReleaseResume,
            Self::ReleaseResume => Self::IdleScan,
        }
    }

    pub fn duration_secs(self) -> f32 {
        match self {
            Self::IdleScan => 4.0,
            Self::SignalPullOver => 2.5,
            Self::RiderSlows => 3.0,
            Self::SaluteExplain => 3.5,
            Self::BreathalyzerTest => 3.5,
            Self::WriteBienBan => 4.0,
            Self::SignOrImpound => 3.0,
            Self::ReleaseResume => 2.5,
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::IdleScan => "Quan sát làn đường",
            Self::SignalPullOver => "Ra hiệu dừng xe",
            Self::RiderSlows => "Xe tấp vào lề",
            Self::SaluteExplain => "Chào điều lệnh & thông báo lỗi",
            Self::BreathalyzerTest => "Đo nồng độ cồn",
            Self::WriteBienBan => "Lập biên bản NĐ 168",
            Self::SignOrImpound => "Ký tên / Tạm giữ xe",
            Self::ReleaseResume => "Hoàn tất & lưu thông",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::IdleScan => "Scanning traffic lane",
            Self::SignalPullOver => "Signalling pull-over",
            Self::RiderSlows => "Rider pulling into bay",
            Self::SaluteExplain => "CAND salute & explain offence",
            Self::BreathalyzerTest => "Breathalyzer check",
            Self::WriteBienBan => "Drafting Decree 168 record",
            Self::SignOrImpound => "Signing / Impound hold",
            Self::ReleaseResume => "Stop complete & resume",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CsgtOffence {
    pub code: &'static str,
    pub law_clause: &'static str,
    pub fine_min_k: u32,
    pub fine_max_k: u32,
    pub points_deducted: u8,
    pub alcohol_mg: f32,
    pub impound_days: u8,
}

const DECREE_168_OFFENCES: [CsgtOffence; 7] = [
    CsgtOffence {
        code: "helmet",
        law_clause: "điểm h khoản 2 Điều 7 NĐ 168/2024",
        fine_min_k: 400,
        fine_max_k: 600,
        points_deducted: 0,
        alcohol_mg: 0.0,
        impound_days: 0,
    },
    CsgtOffence {
        code: "three",
        law_clause: "điểm g khoản 2 Điều 7 NĐ 168/2024",
        fine_min_k: 400,
        fine_max_k: 600,
        points_deducted: 0,
        alcohol_mg: 0.0,
        impound_days: 0,
    },
    CsgtOffence {
        code: "phone",
        law_clause: "điểm đ khoản 4 Điều 7 NĐ 168/2024",
        fine_min_k: 800,
        fine_max_k: 1000,
        points_deducted: 4,
        alcohol_mg: 0.0,
        impound_days: 0,
    },
    CsgtOffence {
        code: "red",
        law_clause: "điểm c khoản 7 Điều 7 NĐ 168/2024",
        fine_min_k: 4000,
        fine_max_k: 6000,
        points_deducted: 4,
        alcohol_mg: 0.0,
        impound_days: 0,
    },
    CsgtOffence {
        code: "alc1",
        law_clause: "điểm a khoản 6 Điều 7 NĐ 168/2024",
        fine_min_k: 2000,
        fine_max_k: 3000,
        points_deducted: 4,
        alcohol_mg: 0.18,
        impound_days: 0,
    },
    CsgtOffence {
        code: "alc2",
        law_clause: "điểm b khoản 8 Điều 7 NĐ 168/2024",
        fine_min_k: 6000,
        fine_max_k: 8000,
        points_deducted: 10,
        alcohol_mg: 0.34,
        impound_days: 7,
    },
    CsgtOffence {
        code: "alc3",
        law_clause: "điểm d khoản 9 Điều 7 NĐ 168/2024",
        fine_min_k: 8000,
        fine_max_k: 10000,
        points_deducted: 0,
        alcohol_mg: 0.49,
        impound_days: 7,
    },
];

const MOCK_PLATES: [&str; 6] = [
    "59-X1 234.56",
    "29-B2 418.92",
    "51-H1 705.14",
    "43-C1 882.30",
    "30-F4 519.07",
    "65-G1 190.44",
];

const MOCK_RIDERS: [&str; 6] = [
    "Nguyễn Minh Tuấn",
    "Trần Thu Hà",
    "Lê Quốc Bảo",
    "Phạm Ngọc Lan",
    "Hoàng Đức Hải",
    "Võ Thanh Mai",
];

const MOCK_OFFICERS: [&str; 4] = [
    "Thượng uý Trần Quốc Hùng",
    "Trung uý Nguyễn Văn Dũng",
    "Đại uý Lê Hoàng Nam",
    "Thượng uý Phạm Minh Khoa",
];

#[derive(Resource, Debug, Clone)]
pub struct CsgtCheckpointState {
    pub step: CsgtStep,
    pub step_elapsed: f32,
    pub stop_index: u32,
    pub active_offence: CsgtOffence,
    pub plate: String,
    pub rider_name: String,
    pub officer_name: String,
    pub impounded_count: u8,
    pub checkpoint_pos: Vec3,
    pub on_duty: bool,
    pub whistle_count: u32,
}

impl Default for CsgtCheckpointState {
    fn default() -> Self {
        Self {
            step: CsgtStep::IdleScan,
            step_elapsed: 0.0,
            stop_index: 0,
            active_offence: DECREE_168_OFFENCES[0].clone(),
            plate: MOCK_PLATES[0].to_string(),
            rider_name: MOCK_RIDERS[0].to_string(),
            officer_name: MOCK_OFFICERS[0].to_string(),
            impounded_count: 0,
            checkpoint_pos: Vec3::ZERO,
            on_duty: true,
            whistle_count: 0,
        }
    }
}

impl CsgtCheckpointState {
    fn sync_stop_details(&mut self) {
        let idx = self.stop_index as usize;
        self.active_offence = DECREE_168_OFFENCES[idx % DECREE_168_OFFENCES.len()].clone();
        self.plate = MOCK_PLATES[idx % MOCK_PLATES.len()].to_string();
        self.rider_name = MOCK_RIDERS[idx % MOCK_RIDERS.len()].to_string();
        self.officer_name = MOCK_OFFICERS[idx % MOCK_OFFICERS.len()].to_string();
    }

    /// Pulls over a live passing street violator (`helmet`/`three`/`phone`/`red`/`alc1..3`),
    /// transitioning immediately into `SignalPullOver` with populated Decree 168 ticket fields.
    pub fn pull_over_violator(
        &mut self,
        plate: impl Into<String>,
        offence_code: &str,
        rider_name: Option<String>,
    ) {
        self.stop_index = self.stop_index.wrapping_add(1);
        let idx = self.stop_index as usize;
        self.active_offence = DECREE_168_OFFENCES
            .iter()
            .find(|o| o.code == offence_code)
            .cloned()
            .unwrap_or_else(|| DECREE_168_OFFENCES[idx % DECREE_168_OFFENCES.len()].clone());
        let p = plate.into();
        self.plate = if p.is_empty() {
            MOCK_PLATES[idx % MOCK_PLATES.len()].to_string()
        } else {
            p
        };
        self.rider_name =
            rider_name.unwrap_or_else(|| MOCK_RIDERS[idx % MOCK_RIDERS.len()].to_string());
        self.officer_name = MOCK_OFFICERS[idx % MOCK_OFFICERS.len()].to_string();
        self.step = CsgtStep::SignalPullOver;
        self.step_elapsed = 0.0;
        self.on_duty = true;
        self.whistle_count = self.whistle_count.wrapping_add(1);
    }

    pub fn advance(&mut self, dt: f32) {
        let _ = self.advance_and_detect_whistle(dt);
    }

    /// Advances the 8-step CSGT stop choreography and returns `true` when entering `SignalPullOver`.
    pub fn advance_and_detect_whistle(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        let mut whistled = false;
        self.step_elapsed += dt;
        let mut guard = 0usize;
        while self.step_elapsed >= self.step.duration_secs() && guard < 16 {
            guard += 1;
            self.step_elapsed -= self.step.duration_secs();
            let prev = self.step;
            self.step = prev.next();
            if prev == CsgtStep::IdleScan && self.step == CsgtStep::SignalPullOver {
                self.stop_index = self.stop_index.wrapping_add(1);
                self.sync_stop_details();
                self.whistle_count = self.whistle_count.wrapping_add(1);
                whistled = true;
            } else if prev == CsgtStep::SignOrImpound
                && self.step == CsgtStep::ReleaseResume
                && self.active_offence.impound_days > 0
            {
                self.impounded_count = self.impounded_count.saturating_add(1).min(4);
            }
        }
        whistled
    }

    pub fn step_with_shift(&mut self, dt: f32, shift_active: bool) -> bool {
        self.on_duty = shift_active;
        if !shift_active {
            self.step = CsgtStep::IdleScan;
            self.step_elapsed = 0.0;
            return false;
        }
        self.advance_and_detect_whistle(dt)
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreetCultureScene {
    CsgtCheckpoint,
    MorningVendors,
    XeOmHammock,
    BarberRepair,
    LunarVotive,
    ParkActivities,
    QuanNhau,
    WeddingTent,
}

#[derive(Component)]
pub struct LunarFlame {
    pub base_scale: Vec3,
    pub phase: f32,
}

#[derive(Component)]
pub struct HammockSway {
    pub base_rot: Quat,
}

#[derive(Component)]
pub struct ParkShuttle {
    pub a: Vec3,
    pub b: Vec3,
    pub peak: f32,
    pub speed: f32,
}

#[derive(Component)]
pub struct ChessMovingPiece {
    pub origin: Vec3,
}

#[derive(Component)]
pub struct NhauClinkingArm {
    pub base_rot: Quat,
    pub phase: f32,
}

#[derive(Component)]
pub struct CsgtOfficerArm {
    pub base_rot: Quat,
}

#[derive(Component)]
pub struct CsgtBreathalyzer;

#[derive(Component)]
pub struct CsgtPulledRider {
    pub bay_pos: Vec3,
    pub yaw: f32,
}

#[derive(Component)]
pub struct CsgtBeaconStrobe {
    pub is_red: bool,
}

/// Marker on Quán Nhậu overhead string bulbs so Day↔Night toggling updates their glow live.
#[derive(Component)]
pub struct NhauBulbNight;

/// Animated rising steam puff on morning *bánh cuốn* brazier or *quán nhậu* charcoal grill.
#[derive(Component)]
pub struct StreetSteamPuff {
    pub origin: Vec3,
    pub phase: f32,
    pub rise_h: f32,
}

/// Tire-repair mechanic (`fixer`) crouching beside scooter with animated wrench motion.
#[derive(Component)]
pub struct StreetFixer {
    pub base_pos: Vec3,
    pub base_rot: Quat,
}

/// Animated Lunar votive paper feeder tossing gold notes into the burning bin.
#[derive(Component)]
pub struct LunarPaperFeeder {
    pub base_rot: Quat,
}

/// Animated *dưỡng sinh* morning exercise stretching arm.
#[derive(Component)]
pub struct DuongSinhArm {
    pub base_rot: Quat,
    pub phase: f32,
}

/// Walking *quán nhậu* waiter carrying beer crates/plates between tables.
#[derive(Component)]
pub struct NhauWaiter {
    pub origin: Vec3,
    pub along: Vec2,
    pub base_yaw: f32,
}

/// 44-move canonical *cờ tướng* opening & middlegame coordinate sequence `(rank_0..9, file_0..8)`.
pub const CO_TUONG_MOVES: [(i8, i8); 44] = [
    (2, 1), (2, 4), (7, 7), (7, 4), (0, 1), (2, 2), (9, 7), (7, 6),
    (0, 0), (0, 1), (9, 8), (9, 7), (3, 2), (4, 2), (6, 2), (5, 2),
    (0, 7), (2, 6), (9, 1), (7, 2), (0, 8), (0, 7), (9, 0), (9, 1),
    (0, 1), (6, 1), (9, 7), (5, 7), (3, 6), (4, 6), (6, 6), (5, 6),
    (2, 7), (4, 7), (7, 1), (5, 1), (0, 2), (2, 4), (9, 2), (7, 4),
    (0, 3), (1, 4), (9, 3), (8, 4),
];

fn push_street_person(b: &mut StreetMeshBuilder, pos: Vec3, yaw: f32, shirt: &str, pants: &str, hat: Option<&str>) {
    let rot = Quat::from_rotation_y(yaw);
    b.push_box_rot(pos + rot * Vec3::new(0.0, 0.35, -0.08), Vec3::new(0.13, 0.70, 0.13), rot, pants);
    b.push_box_rot(pos + rot * Vec3::new(0.0, 0.35, 0.08), Vec3::new(0.13, 0.70, 0.13), rot, pants);
    b.push_box_rot(pos + rot * Vec3::new(0.0, 0.96, 0.0), Vec3::new(0.24, 0.52, 0.36), rot, shirt);
    b.push_sphere(pos + Vec3::new(0.0, 1.38, 0.0), Vec3::splat(0.125), "#E8C2A0");
    if let Some(hcol) = hat {
        b.push_cyl(pos + Vec3::new(0.0, 1.54, 0.0), 0.02, 0.22, 0.16, 10, hcol);
    } else {
        b.push_sphere(pos + Vec3::new(0.0, 1.43, 0.0), Vec3::new(0.13, 0.09, 0.13), "#241E1A");
    }
}

fn push_parked_scooter(b: &mut StreetMeshBuilder, pos: Vec3, yaw: f32, paint: &str) {
    let rot = Quat::from_rotation_y(yaw);
    b.push_box_rot(pos + rot * Vec3::new(-0.25, 0.56, 0.0), Vec3::new(0.95, 0.32, 0.34), rot, paint);
    b.push_box_rot(pos + rot * Vec3::new(0.45, 0.74, 0.0), Vec3::new(0.20, 0.62, 0.40), rot, paint);
    b.push_box_rot(pos + rot * Vec3::new(-0.22, 0.78, 0.0), Vec3::new(0.70, 0.10, 0.30), rot, "#1C1E22");
    for x in [-0.52_f32, 0.52] {
        b.push_cyl_rot(
            pos + rot * Vec3::new(x, 0.25, 0.0),
            0.25,
            0.25,
            0.10,
            10,
            rot * Quat::from_rotation_x(FRAC_PI_2),
            "#16181C",
        );
    }
}

fn push_seated_person(b: &mut StreetMeshBuilder, pos: Vec3, yaw: f32, seat_h: f32, shirt: &str, pants: &str) {
    let rot = Quat::from_rotation_y(yaw);
    for leg_z in [-0.09_f32, 0.09] {
        b.push_box_rot(pos + rot * Vec3::new(0.0, seat_h * 0.5, leg_z), Vec3::new(0.12, seat_h, 0.12), rot, pants);
        b.push_box_rot(pos + rot * Vec3::new(0.14, seat_h - 0.02, leg_z), Vec3::new(0.24, 0.12, 0.12), rot, pants);
    }
    b.push_box_rot(pos + rot * Vec3::new(-0.04, seat_h + 0.26, 0.0), Vec3::new(0.22, 0.46, 0.34), rot, shirt);
    b.push_sphere(pos + rot * Vec3::new(-0.02, seat_h + 0.64, 0.0), Vec3::splat(0.115), "#E8C2A0");
    b.push_sphere(pos + rot * Vec3::new(-0.02, seat_h + 0.69, 0.0), Vec3::new(0.12, 0.08, 0.12), "#2B2420");
}

fn push_table_legs(b: &mut StreetMeshBuilder, f: &SpotFrame, cx: f32, cz: f32, hx: f32, hz: f32, h: f32, hex: &str) {
    let rot = f.face_out_rot();
    for sx in [-hx, hx] {
        for sz in [-hz, hz] {
            b.push_box_rot(f.at(cx + sx, cz + sz, h * 0.5), Vec3::new(0.035, h, 0.035), rot, hex);
        }
    }
}

fn spawn_scheduled_mesh(
    b: StreetMeshBuilder,
    kind: Option<VignetteKind>,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    ba: &mut BackdropAssets,
    mat: Handle<StandardMaterial>,
) {
    if let Some(ent) = b.spawn(commands, meshes, ba, mat) {
        if let Some(k) = kind {
            commands.entity(ent).insert(ScheduledVignette { kind: k });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_street_scenes_b(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    grid: &CityGridData,
    finder: &mut SpotFinder,
    signs_mat: Handle<StandardMaterial>,
    night: bool,
) {
    spawn_street_scenes_b_with_city(
        commands, meshes, materials, ba, grid, finder, signs_mat, night, "hn",
    );
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_street_scenes_b_with_city(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ba: &mut BackdropAssets,
    grid: &CityGridData,
    finder: &mut SpotFinder,
    signs_mat: Handle<StandardMaterial>,
    night: bool,
    _city: &str,
) {
    let mut b = StreetMeshBuilder::default();
    let mut b_csgt = StreetMeshBuilder::default();
    let mut b_morning = StreetMeshBuilder::default();
    let mut b_lunar = StreetMeshBuilder::default();
    let mut b_duong_sinh = StreetMeshBuilder::default();
    let mut b_badminton = StreetMeshBuilder::default();
    let mut b_dacau = StreetMeshBuilder::default();
    let mut b_kids = StreetMeshBuilder::default();
    let mut b_chess = StreetMeshBuilder::default();
    let mut b_nhau = StreetMeshBuilder::default();
    let mut b_wed = StreetMeshBuilder::default();

    // ==================== 1. CSGT TRAFFIC POLICE CHECKPOINT (`street-csgt.js`) ====================
    let csgt_z = if grid.layout.is_hq() {
        grid.sb.z1 + STREET_W + 1.25
    } else {
        grid.sb.z1 - 0.65
    };
    let csgt_pos = Vec3::new(grid.sb.x1 - 1.2, PAVE_Y, csgt_z);
    for dx in [-1.8_f32, -0.6, 0.6, 1.8] {
        // Orange traffic cones along the kerb
        b_csgt.push_cyl(csgt_pos + Vec3::new(dx, 0.22, 0.35), 0.04, 0.16, 0.44, 8, "#F26419");
        b_csgt.push_cyl(csgt_pos + Vec3::new(dx, 0.26, 0.35), 0.09, 0.11, 0.08, 8, "#F4F6F8");
    }
    // 2 white C.S.G.T patrol motorbikes + blue stripe + strobe lights
    for (mx, yaw) in [(-1.3_f32, 0.15_f32), (-0.3, -0.10)] {
        push_parked_scooter(&mut b_csgt, csgt_pos + Vec3::new(mx, 0.0, -0.35), yaw, "#F2F4F6");
        let mrot = Quat::from_rotation_y(yaw);
        b_csgt.push_box_rot(csgt_pos + Vec3::new(mx, 0.0, -0.35) + mrot * Vec3::new(-0.56, 0.90, 0.0), Vec3::new(0.42, 0.08, 0.44), mrot, "#1C4FA6");
        b_csgt.push_cyl(csgt_pos + Vec3::new(mx, 0.0, -0.35) + mrot * Vec3::new(-0.68, 1.24, 0.0), 0.02, 0.02, 0.32, 6, "#2B2F36");
    }
    for (is_red, sx) in [(true, -1.3_f32), (false, -0.3_f32)] {
        let m = ba.add_mesh(meshes, Mesh::from(Cuboid::new(0.07, 0.06, 0.14)));
        let lmat = ba.mat_emissive(materials, if is_red { "#FF3B30" } else { "#3F8CFF" }, 2.2);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            ScheduledVignette { kind: VignetteKind::CsgtCheckpoint },
            CsgtBeaconStrobe { is_red },
            Mesh3d(m),
            MeshMaterial3d(lmat),
            Transform::from_translation(csgt_pos + Vec3::new(sx - 0.65, 1.42, -0.35)),
        ));
    }
    // 2 yellow-uniform officers (reflective vest after dark) + officer arm with whistle/baton + breathalyzer wand
    let officer_top = if night { "#C9F23A" } else { "#D3AF48" };
    push_street_person(&mut b_csgt, csgt_pos + Vec3::new(0.85, 0.0, 0.0), FRAC_PI_2, officer_top, "#D3AF48", Some("#D3AF48"));
    push_street_person(&mut b_csgt, csgt_pos + Vec3::new(-0.8, 0.0, -0.85), 0.4, officer_top, "#D3AF48", Some("#D3AF48"));
    // Officer articulated right arm + traffic baton
    let mut arm_b = StreetMeshBuilder::default();
    arm_b.push_box(Vec3::new(0.0, -0.18, 0.0), Vec3::new(0.09, 0.36, 0.09), officer_top);
    arm_b.push_cyl(Vec3::new(0.0, -0.52, 0.0), 0.022, 0.022, 0.42, 6, "#C8102E");
    let arm_mesh = ba.add_mesh(meshes, arm_b.build());
    let arm_mat = ba.mat(materials, "#FFFFFF", 0.72, 0.08);
    let officer_arm_base = Quat::from_rotation_y(FRAC_PI_2);
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        ScheduledVignette { kind: VignetteKind::CsgtCheckpoint },
        CsgtOfficerArm { base_rot: officer_arm_base },
        Mesh3d(arm_mesh),
        MeshMaterial3d(arm_mat.clone()),
        Transform::from_translation(csgt_pos + Vec3::new(1.04, 1.24, 0.14)).with_rotation(officer_arm_base),
    ));
    // Breathalyzer wand held during BreathalyzerTest
    let mut bw_b = StreetMeshBuilder::default();
    bw_b.push_box(Vec3::ZERO, Vec3::new(0.06, 0.15, 0.05), "#23262B");
    bw_b.push_cyl(Vec3::new(0.06, 0.04, 0.0), 0.008, 0.008, 0.09, 6, "#F4F4F2");
    let bw_mesh = ba.add_mesh(meshes, bw_b.build());
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        CsgtBreathalyzer,
        Mesh3d(bw_mesh),
        MeshMaterial3d(arm_mat.clone()),
        Transform::from_translation(csgt_pos + Vec3::new(0.55, 1.15, 0.25)),
        Visibility::Hidden,
    ));
    // Pulled-over commuter scooter + rider + 2 parked impounded scooters behind barricade
    let mut pull_b = StreetMeshBuilder::default();
    push_parked_scooter(&mut pull_b, Vec3::ZERO, 0.0, "#2E86DE");
    push_street_person(&mut pull_b, Vec3::new(-0.08, 0.0, 0.34), 0.0, "#3F7CC4", "#2B2F36", Some("#F4F5F7"));
    let pull_mesh = ba.add_mesh(meshes, pull_b.build());
    let pull_bay = csgt_pos + Vec3::new(0.15, 0.0, 0.85);
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        ScheduledVignette { kind: VignetteKind::CsgtCheckpoint },
        CsgtPulledRider { bay_pos: pull_bay, yaw: 0.0 },
        Mesh3d(pull_mesh),
        MeshMaterial3d(arm_mat.clone()),
        Transform::from_translation(pull_bay).with_scale(Vec3::ZERO),
    ));
    push_parked_scooter(&mut b_csgt, csgt_pos + Vec3::new(-2.1, 0.0, -0.75), 0.25, "#D9534F");
    push_parked_scooter(&mut b_csgt, csgt_pos + Vec3::new(-2.7, 0.0, -0.75), 0.22, "#3B3B3B");
    // Checkpoint A-frame sign [0, 256, 256, 128]
    b_csgt.push_box(csgt_pos + Vec3::new(1.65, 0.48, -0.15), Vec3::new(0.84, 0.56, 0.06), "#1C4FA6");
    let csgt_sign_q = spawn_backdrop_uv_quad(
        commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, [0.0, 256.0, 256.0, 128.0],
        csgt_pos + Vec3::new(1.65, 0.48, -0.11), Vec2::new(0.80, 0.48), Quat::IDENTITY,
    );
    commands.entity(csgt_sign_q).insert(ScheduledVignette { kind: VignetteKind::CsgtCheckpoint });
    commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::CsgtCheckpoint, Transform::from_translation(csgt_pos)));

    // ==================== 2. MORNING XÔI & BÁNH CUỐN (`street-morning.js`) ====================
    if let Some(f) = finder
        .find(3.8, 1.2, 1.95, true, 52.0)
        .or_else(|| finder.find(3.8, 1.2, 1.95, true, 78.0))
    {
        let rot = f.face_out_rot();
        // Gánh xôi: 2 woven baskets with sticky rice & banana leaf + bamboo shoulder pole
        for bx in [-1.55_f32, -0.75] {
            b_morning.push_cyl(f.at(bx, 0.18, 0.11), 0.24, 0.20, 0.22, 10, "#B98A4E");
            b_morning.push_sphere(f.at(bx, 0.18, 0.22), Vec3::new(0.21, 0.09, 0.21), "#F4F1E6");
            b_morning.push_sphere(f.at(bx + 0.03, 0.16, 0.25), Vec3::new(0.18, 0.05, 0.15), "#4E8B3A");
        }
        b_morning.push_box_rot(f.at(-1.15, -0.52, 0.04), Vec3::new(1.75, 0.04, 0.05), rot, "#C9A86A");
        // Bánh cuốn brazier + steaming pot + legged blue plastic table + red/blue stools
        b_morning.push_cyl(f.at(0.55, -0.12, 0.13), 0.19, 0.22, 0.26, 10, "#3B3F45");
        b_morning.push_cyl(f.at(0.55, -0.12, 0.36), 0.27, 0.25, 0.22, 12, "#C9CED6");
        b_morning.push_cyl(f.at(0.55, -0.12, 0.48), 0.25, 0.25, 0.015, 12, "#F4F4F4");
        b_morning.push_box_rot(f.at(1.38, 0.12, 0.31), Vec3::new(0.54, 0.04, 0.46), rot, "#2F6FB5");
        push_table_legs(&mut b_morning, &f, 1.38, 0.12, 0.22, 0.18, 0.31, "#2F6FB5");
        b_morning.push_cyl(f.at(1.38, -0.40, 0.12), 0.13, 0.11, 0.24, 8, "#2E6FD1");
        b_morning.push_cyl(f.at(1.92, 0.12, 0.12), 0.13, 0.11, 0.24, 8, "#D62F2F");
        push_street_person(&mut b_morning, f.at(-1.15, -0.30, 0.0), f.yaw, "#8E5B9A", "#2B2B2B", Some("#E3C88B"));
        push_street_person(&mut b_morning, f.at(0.55, -0.58, 0.0), f.yaw, "#E8D9C4", "#5B4B3B", None);
        push_seated_person(&mut b_morning, f.at(1.92, 0.12, 0.0), f.yaw + PI, 0.24, "#3F7CC4", "#2B2F36");
        // Commuter scooter stopped at kerb buying morning xôi
        push_parked_scooter(&mut b_morning, f.at(-1.85, 0.85, 0.0), f.yaw + 0.15, "#C83E3B");
        push_street_person(&mut b_morning, f.at(-1.45, 0.65, 0.0), f.yaw + PI, "#2F6FB5", "#2B2F36", Some("#F4F5F7"));
        // Rising steam puffs above the bánh cuốn steaming pot
        let steam_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.085)));
        let steam_mat = ba.mat_blend(materials, "#FFFFFF", 0.34, 0.9, true);
        for k in 0..3 {
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                ScheduledVignette { kind: VignetteKind::MorningXoi },
                StreetSteamPuff {
                    origin: f.at(0.55, -0.12, 0.52),
                    phase: k as f32 * 2.1,
                    rise_h: 0.72,
                },
                Mesh3d(steam_mesh.clone()),
                MeshMaterial3d(steam_mat.clone()),
                Transform::from_translation(f.at(0.55, -0.12, 0.56)),
            ));
        }
        // UV-cropped "XÔI · BÁNH CUỐN" sign [0, 0, 256, 128]
        let sign_q = spawn_backdrop_uv_quad(
            commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, [0.0, 0.0, 256.0, 128.0],
            f.at(-0.25, 0.56, 0.26), Vec2::new(0.62, 0.30), rot * Quat::from_rotation_x(-0.28),
        );
        commands.entity(sign_q).insert(ScheduledVignette { kind: VignetteKind::MorningXoi });
        commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::MorningVendors, Transform::from_translation(f.origin)));
    }

    // ==================== 3. XE ÔM CORNER & CATENARY 4-STRIPE HAMMOCK (`street-corner.js`) ====================
    if let Some(f) = finder
        .find(3.4, 0.8, 0.65, false, 52.0)
        .or_else(|| finder.find(3.4, 0.8, 0.65, false, 78.0))
    {
        for (k, (bx, col)) in [(-1.1_f32, "#7A1F2B"), (0.0, "#2B3A67"), (1.1, "#3B3B3B")].iter().enumerate() {
            push_parked_scooter(&mut b, f.at(*bx, 0.0, 0.0), f.yaw + (k as f32 - 1.0) * 0.12, col);
            push_street_person(&mut b, f.at(*bx - 0.15, -0.45, 0.0), f.yaw, "#8C7B5A", "#4A4A52", Some("#6B7A4B"));
        }
        // Curved 12-segment catenary 4-stripe hammock (võng) slung between two sidewalk posts/trees
        let h_anchor = f.at(0.0, -2.1, 1.18);
        b.push_cyl(f.at(-1.35, -2.1, 0.68), 0.06, 0.08, 1.36, 6, "#5B4433");
        b.push_cyl(f.at(1.35, -2.1, 0.68), 0.06, 0.08, 1.36, 6, "#5B4433");
        let mut ham_b = StreetMeshBuilder::default();
        let stripes = ["#D63B3B", "#2E6FD1", "#F2C200", "#2A9D8F"];
        let (e0, e1, sag, segs) = (-1.02_f32, 1.02_f32, 0.56_f32, 12usize);
        for k in 0..segs {
            let u0 = k as f32 / segs as f32;
            let u1 = (k + 1) as f32 / segs as f32;
            let x0 = e0 + (e1 - e0) * u0;
            let x1 = e0 + (e1 - e0) * u1;
            let y0 = -sag * 4.0 * u0 * (1.0 - u0);
            let y1 = -sag * 4.0 * u1 * (1.0 - u1);
            let seg_len = (x1 - x0).hypot(y1 - y0);
            let ang = (y1 - y0).atan2(x1 - x0);
            let w = 0.42 + 0.18 * (PI * (u0 + u1) * 0.5).sin();
            let srot = Quat::from_rotation_z(ang);
            let col = stripes[k % 4];
            ham_b.push_box_rot(Vec3::new((x0 + x1) * 0.5, (y0 + y1) * 0.5, 0.0), Vec3::new(seg_len + 0.012, 0.025, w), srot, col);
            for ez in [-w * 0.5, w * 0.5] {
                ham_b.push_box_rot(Vec3::new((x0 + x1) * 0.5, (y0 + y1) * 0.5 + 0.07, ez), Vec3::new(seg_len + 0.012, 0.025, 0.06), srot, col);
            }
        }
        // Ropes + sleeping xe ôm driver reclining inside the catenary curve
        for &(end_x, sling_x) in &[(-1.35_f32, e0), (1.35_f32, e1)] {
            for rz in [-0.14_f32, 0.14] {
                ham_b.push_bar(Vec3::new(end_x, 0.05, rz * 0.2), Vec3::new(sling_x, 0.0, rz), 0.012, 4, "#D8CBA8");
            }
        }
        ham_b.push_box(Vec3::new(0.05, -sag + 0.11, 0.0), Vec3::new(0.56, 0.18, 0.30), "#E8E4DA");
        ham_b.push_box(Vec3::new(-0.46, -sag + 0.15, 0.0), Vec3::new(0.48, 0.14, 0.24), "#4A4A52");
        ham_b.push_sphere(Vec3::new(0.42, -sag + 0.18, 0.0), Vec3::splat(0.115), "#E8C2A0");
        ham_b.push_cyl(Vec3::new(0.44, -sag + 0.26, 0.0), 0.13, 0.18, 0.06, 8, "#E3C88B");
        let ham_mesh = ba.add_mesh(meshes, ham_b.build());
        let ham_mat = ba.mat(materials, "#FFFFFF", 0.85, 0.0);
        let base_rot = f.face_out_rot();
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            HammockSway { base_rot },
            Mesh3d(ham_mesh),
            MeshMaterial3d(ham_mat),
            Transform::from_translation(h_anchor).with_rotation(base_rot),
        ));
        commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::XeOmHammock, Transform::from_translation(f.origin)));
    }

    // ==================== 4. SIDEWALK BARBER & VÁ XE TIRE REPAIR (`street-repair.js`) ====================
    if let Some(f) = finder
        .find(4.6, 1.3, 2.0, true, 56.0)
        .or_else(|| finder.find(4.6, 1.3, 2.0, true, 82.0))
    {
        let rot = f.face_out_rot();
        // Barber mirror on post + red barber chair with 4 chrome legs, hydraulic column & footrest + seated customer + barber
        b.push_box_rot(f.at(-1.75, 0.0, 0.95), Vec3::new(0.10, 1.90, 0.10), rot, "#7A5A3A");
        b.push_box_rot(f.at(-1.68, 0.0, 1.45), Vec3::new(0.04, 0.48, 0.38), rot, "#8A6A4A");
        b.push_box_rot(f.at(-1.65, 0.0, 1.45), Vec3::new(0.02, 0.40, 0.30), rot, "#D3E6F0");
        b.push_cyl(f.at(-1.05, 0.0, 0.18), 0.045, 0.05, 0.36, 8, "#B9C0C8");
        for (lx, lz) in [(-0.17_f32, -0.17_f32), (-0.17, 0.17), (0.17, -0.17), (0.17, 0.17)] {
            b.push_box_rot(f.at(-1.05 + lx, lz, 0.18), Vec3::new(0.03, 0.36, 0.03), rot, "#B9C0C8");
        }
        b.push_box_rot(f.at(-1.26, 0.0, 0.12), Vec3::new(0.12, 0.025, 0.34), rot, "#B9C0C8");
        b.push_box_rot(f.at(-1.05, 0.0, 0.38), Vec3::new(0.42, 0.06, 0.42), rot, "#B5122B");
        b.push_box_rot(f.at(-0.84, 0.0, 0.64), Vec3::new(0.06, 0.48, 0.40), rot, "#B5122B");
        push_seated_person(&mut b, f.at(-1.05, 0.0, 0.0), f.yaw + PI, 0.38, "#F7F7F5", "#2B2F36");
        push_street_person(&mut b, f.at(-0.45, 0.0, 0.0), f.yaw + PI, "#F2F4F7", "#2B2F36", None);

        // Sửa xe / Vá xe: stacked black tires, red air compressor, water basin, scooter on stand
        for k in 0..3 {
            b.push_cyl(f.at(0.55, -0.25, 0.08 + k as f32 * 0.16), 0.24, 0.24, 0.14, 12, "#1C1E22");
        }
        b.push_cyl_rot(f.at(1.15, -0.35, 0.26), 0.16, 0.16, 0.56, 10, rot * Quat::from_rotation_z(FRAC_PI_2), "#C8102E");
        b.push_cyl(f.at(1.15, 0.25, 0.10), 0.22, 0.18, 0.18, 10, "#2E86DE");
        push_parked_scooter(&mut b, f.at(1.80, 0.15, 0.0), f.yaw, "#D9534F");
        // Tire-repair mechanic (`fixer`) crouching beside scooter wheel with wrench
        let mut fixer_b = StreetMeshBuilder::default();
        push_seated_person(&mut fixer_b, Vec3::ZERO, 0.0, 0.22, "#2B4C7E", "#23262B");
        fixer_b.push_box(Vec3::new(0.28, 0.34, 0.08), Vec3::new(0.24, 0.03, 0.04), "#B9C0C8");
        let fixer_mesh = ba.add_mesh(meshes, fixer_b.build());
        let fixer_pos = f.at(1.42, 0.42, 0.0);
        let fixer_rot = Quat::from_rotation_y(f.yaw - 0.5);
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            StreetFixer {
                base_pos: fixer_pos,
                base_rot: fixer_rot,
            },
            Mesh3d(fixer_mesh),
            MeshMaterial3d(arm_mat.clone()),
            Transform::from_translation(fixer_pos).with_rotation(fixer_rot),
        ));
        // UV-cropped "VÁ XE" board [256, 0, 256, 128]
        b.push_box_rot(f.at(1.55, 0.72, 0.42), Vec3::new(0.76, 0.44, 0.05), rot, "#1E2125");
        spawn_backdrop_uv_quad(
            commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, [256.0, 0.0, 256.0, 128.0],
            f.at(1.55, 0.76, 0.42), Vec2::new(0.72, 0.38), rot,
        );
        commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::BarberRepair, Transform::from_translation(f.origin)));
    }

    // ==================== 5. LUNAR VOTIVE BURNING BIN (`street-lunar.js`) ====================
    let lunar_origin = if let Some(pf) = grid.plain_fronts.first() {
        Vec3::new(pf.x + if pf.dir == ShopDir::PosX { 0.85 } else { 0.0 }, PAVE_Y, pf.z + if pf.dir == ShopDir::PosZ { 0.85 } else { 0.0 })
    } else {
        Vec3::new(grid.sb.x0 + 1.4, PAVE_Y, grid.sb.z1 - 0.75)
    };
    b_lunar.push_cyl(lunar_origin + Vec3::new(0.0, 0.28, 0.0), 0.21, 0.19, 0.42, 12, "#4A4C50");
    for (bx, bz) in [(-0.12_f32, -0.08_f32), (0.12, -0.08), (0.0, 0.13)] {
        b_lunar.push_box(lunar_origin + Vec3::new(bx, 0.04, bz), Vec3::new(0.10, 0.08, 0.10), "#A0522D");
    }
    b_lunar.push_box(lunar_origin + Vec3::new(0.42, 0.08, 0.0), Vec3::new(0.24, 0.14, 0.17), "#E8C14A");
    let tab = lunar_origin + Vec3::new(-0.72, 0.0, 0.0);
    b_lunar.push_box(tab + Vec3::new(0.0, 0.50, 0.0), Vec3::new(0.50, 0.03, 0.36), "#B5122B");
    for (lx, lz) in [(-0.21_f32, -0.15_f32), (-0.21, 0.15), (0.21, -0.15), (0.21, 0.15)] {
        b_lunar.push_box(tab + Vec3::new(lx, 0.25, lz), Vec3::new(0.03, 0.50, 0.03), "#8E0B1E");
    }
    b_lunar.push_cyl(tab + Vec3::new(-0.12, 0.54, 0.0), 0.11, 0.09, 0.03, 10, "#F2F2F2");
    b_lunar.push_sphere(tab + Vec3::new(-0.12, 0.60, 0.0), Vec3::splat(0.055), "#F28C28");
    b_lunar.push_cyl(tab + Vec3::new(0.12, 0.60, 0.04), 0.04, 0.05, 0.16, 8, "#3A6FB0");
    b_lunar.push_sphere(tab + Vec3::new(0.12, 0.72, 0.04), Vec3::splat(0.075), "#F2C200");
    // Second votive burning bin further down the shophouse frontage (`street-lunar.js`: 2 bins)
    let lunar_bin2 = lunar_origin + Vec3::new(4.2, 0.0, 0.0);
    b_lunar.push_cyl(lunar_bin2 + Vec3::new(0.0, 0.28, 0.0), 0.21, 0.19, 0.42, 12, "#4A4C50");
    b_lunar.push_box(lunar_bin2 + Vec3::new(0.38, 0.08, 0.0), Vec3::new(0.22, 0.13, 0.16), "#E8C14A");
    // Animated paper-money feeder crouching by the primary bin tossing gold notes
    let mut feeder_b = StreetMeshBuilder::default();
    push_seated_person(&mut feeder_b, Vec3::ZERO, 0.0, 0.22, "#7C5286", "#2B2F36");
    feeder_b.push_box(Vec3::new(0.28, 0.48, 0.06), Vec3::new(0.14, 0.015, 0.09), "#F2C94C");
    let feeder_mesh = ba.add_mesh(meshes, feeder_b.build());
    let feeder_rot = Quat::from_rotation_y(-FRAC_PI_2);
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        ScheduledVignette { kind: VignetteKind::LunarVotive },
        LunarPaperFeeder { base_rot: feeder_rot },
        Mesh3d(feeder_mesh),
        MeshMaterial3d(arm_mat.clone()),
        Transform::from_translation(lunar_origin + Vec3::new(0.0, 0.0, 0.56)).with_rotation(feeder_rot),
    ));
    let flame_mesh = ba.add_mesh(meshes, Mesh::from(Cone::new(0.08, 0.38)));
    let flame_mat_a = ba.mat_emissive(materials, "#FF8A24", 2.8);
    let flame_mat_b = ba.mat_emissive(materials, "#FFD84A", 2.8);
    for (bin_idx, bin_pos) in [lunar_origin, lunar_bin2].iter().enumerate() {
        for k in 0..3 {
            let ang = (k as f32 / 3.0) * TAU + bin_idx as f32 * 0.7;
            let mat = if (k + bin_idx) % 2 == 0 { flame_mat_a.clone() } else { flame_mat_b.clone() };
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                ScheduledVignette { kind: VignetteKind::LunarVotive },
                LunarFlame {
                    base_scale: Vec3::ONE,
                    phase: (bin_idx * 3 + k) as f32 * 1.4,
                },
                Mesh3d(flame_mesh.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(*bin_pos + Vec3::new(ang.cos() * 0.07, 0.62, ang.sin() * 0.07)),
            ));
        }
    }
    commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::LunarVotive, Transform::from_translation(lunar_origin)));

    // ==================== 6. PARK ACTIVITIES: DƯỠNG SINH, ĐÁ CẦU, BADMINTON, KIDS & CỜ TƯỚNG (`street-park.js`) ====================
    let park_center = if let Some(plaza) = grid.plazas.first() {
        Vec3::new((plaza[0] + plaza[1]) * 0.5, GY + 0.20, (plaza[2] + plaza[3]) * 0.5)
    } else {
        Vec3::new(grid.office_mid.x + 14.0, LAWN_Y, grid.office_mid.y + 14.0)
    };
    for &(dx, dz, bw, bd) in &[
        (0.0_f32, -3.6_f32, 1.8_f32, 0.42_f32),
        (0.0, 3.6, 1.8, 0.42),
        (-3.6, 0.0, 0.42, 1.8),
        (3.6, 0.0, 0.42, 1.8),
    ] {
        b.push_box(park_center + Vec3::new(dx, 0.22, dz), Vec3::new(bw, 0.44, bd), "#C9C5BC");
    }
    // Park bench sitters enjoying the shade (`street-park.js`)
    push_seated_person(&mut b_chess, park_center + Vec3::new(-0.35, 0.0, -3.6), FRAC_PI_2, 0.44, "#4A78B5", "#2B2F36");
    push_seated_person(&mut b_chess, park_center + Vec3::new(0.40, 0.0, -3.6), FRAC_PI_2, 0.44, "#D98A6C", "#363D4C");
    push_seated_person(&mut b_chess, park_center + Vec3::new(-3.6, 0.0, 0.25), 0.0, 0.44, "#5E8C61", "#2B2F36");
    // Morning dưỡng sinh exercise line + animated stretching arms + bluetooth speaker
    let ds_arm_mesh = ba.add_mesh(meshes, Mesh::from(Cuboid::new(0.08, 0.38, 0.08)));
    let ds_arm_mat = ba.mat(materials, "#F2F2F2", 0.78, 0.0);
    for k in 0..4 {
        let p = park_center + Vec3::new(-2.4 + k as f32 * 1.1, 0.0, -2.0);
        push_street_person(&mut b_duong_sinh, p, FRAC_PI_2, "#F2F2F2", "#363D4C", None);
        for side in [-0.22_f32, 0.22] {
            let base_rot = Quat::from_rotation_y(FRAC_PI_2);
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                ScheduledVignette { kind: VignetteKind::ParkDuongSinh },
                DuongSinhArm {
                    base_rot,
                    phase: k as f32 * 0.25 + if side > 0.0 { 0.0 } else { 0.35 },
                },
                Mesh3d(ds_arm_mesh.clone()),
                MeshMaterial3d(ds_arm_mat.clone()),
                Transform::from_translation(p + Vec3::new(side, 1.16, 0.0)).with_rotation(base_rot),
            ));
        }
    }
    b_duong_sinh.push_box(park_center + Vec3::new(-0.8, 0.14, -1.2), Vec3::new(0.24, 0.28, 0.18), "#22262E");
    // Badminton net + 2 players + flying shuttlecock
    b_badminton.push_cyl(park_center + Vec3::new(0.0, 0.78, -1.5), 0.025, 0.025, 1.56, 6, "#2B2F36");
    b_badminton.push_cyl(park_center + Vec3::new(0.0, 0.78, 1.5), 0.025, 0.025, 1.56, 6, "#2B2F36");
    b_badminton.push_box(park_center + Vec3::new(0.0, 1.48, 0.0), Vec3::new(0.03, 0.05, 3.0), "#F4F6F8");
    push_street_person(&mut b_badminton, park_center + Vec3::new(-2.1, 0.0, 0.5), 0.0, "#2A9D8F", "#2F3A4C", None);
    push_street_person(&mut b_badminton, park_center + Vec3::new(2.1, 0.0, 0.5), PI, "#E8742A", "#2F3A4C", None);
    // Đá cầu circle (2 kickers on far square/edge)
    push_street_person(&mut b_dacau, park_center + Vec3::new(-1.8, 0.0, 2.1), 0.0, "#F2C200", "#2F3A4C", None);
    push_street_person(&mut b_dacau, park_center + Vec3::new(0.2, 0.0, 2.1), PI, "#E8473B", "#363D4C", None);
    // Afternoon kids playing around plaza
    push_street_person(&mut b_kids, park_center + Vec3::new(-1.2, 0.0, 1.2), 0.6, "#F28FA8", "#3B3B3B", None);
    push_street_person(&mut b_kids, park_center + Vec3::new(1.1, 0.0, -0.8), 2.4, "#2E86DE", "#2F3A4C", None);

    let shuttle_mesh = ba.add_mesh(meshes, Mesh::from(Cone::new(0.075, 0.13)));
    let shuttle_mat = ba.mat_emissive(materials, "#FFFFFF", 0.7);
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        ScheduledVignette { kind: VignetteKind::ParkBadminton },
        ParkShuttle {
            a: park_center + Vec3::new(-1.85, 1.25, 0.5),
            b: park_center + Vec3::new(1.85, 1.25, 0.5),
            peak: 1.55,
            speed: 1.35,
        },
        Mesh3d(shuttle_mesh.clone()),
        MeshMaterial3d(shuttle_mat.clone()),
        Transform::from_translation(park_center + Vec3::new(0.0, 2.2, 0.5)),
    ));
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        ScheduledVignette { kind: VignetteKind::ParkDaCau },
        ParkShuttle {
            a: park_center + Vec3::new(-1.6, 0.55, 2.1),
            b: park_center + Vec3::new(0.0, 0.55, 2.1),
            peak: 1.05,
            speed: 2.1,
        },
        Mesh3d(shuttle_mesh),
        MeshMaterial3d(shuttle_mat),
        Transform::from_translation(park_center + Vec3::new(-0.8, 1.2, 2.1)),
    ));

    // Cờ tướng (Chinese chess) low table WITH 4 GROUND LEGS + 32 discs + moving piece + 2 seated elders + 2 watchers + trà đá sign
    let chess = park_center + Vec3::new(2.2, 0.0, 2.2);
    b_chess.push_box(chess + Vec3::new(0.0, 0.44, 0.0), Vec3::new(0.68, 0.05, 0.62), "#2F6FB5");
    for (lx, lz) in [(-0.29_f32, -0.26_f32), (-0.29, 0.26), (0.29, -0.26), (0.29, 0.26)] {
        b_chess.push_box(chess + Vec3::new(lx, 0.22, lz), Vec3::new(0.045, 0.44, 0.045), "#2F6FB5");
    }
    b_chess.push_cyl(chess + Vec3::new(-0.62, 0.15, 0.0), 0.15, 0.13, 0.30, 8, "#D62F2F");
    b_chess.push_cyl(chess + Vec3::new(0.62, 0.15, 0.0), 0.15, 0.13, 0.30, 8, "#2E6FD1");
    b_chess.push_box(chess + Vec3::new(0.0, 0.475, 0.0), Vec3::new(0.46, 0.012, 0.42), "#E8C88A");
    for side_idx in 0..2 {
        let mark_col = if side_idx == 0 { "#C8102E" } else { "#1E2125" };
        for (rank_row, files) in [(0usize, &[0usize, 1, 2, 3, 4, 5, 6, 7, 8][..]), (2, &[1, 7][..]), (3, &[0, 2, 4, 6, 8][..])] {
            let r = if side_idx == 0 { rank_row } else { 9 - rank_row };
            for &fl in files {
                if side_idx == 0 && rank_row == 3 && fl == 4 {
                    continue; // rendered dynamically by ChessMovingPiece
                }
                let px = (r as f32 - 4.5) * 0.044;
                let pz = (fl as f32 - 4.0) * 0.044;
                b_chess.push_cyl(chess + Vec3::new(px, 0.487, pz), 0.017, 0.017, 0.012, 8, "#EAD7B0");
                b_chess.push_cyl(chess + Vec3::new(px, 0.495, pz), 0.011, 0.011, 0.004, 8, mark_col);
            }
        }
    }
    let mut piece_b = StreetMeshBuilder::default();
    piece_b.push_cyl(Vec3::ZERO, 0.018, 0.018, 0.014, 10, "#EAD7B0");
    piece_b.push_cyl(Vec3::new(0.0, 0.008, 0.0), 0.012, 0.012, 0.004, 10, "#C8102E");
    let piece_mesh = ba.add_mesh(meshes, piece_b.build());
    let shared_piece_mat = ba.mat(materials, "#FFFFFF", 0.72, 0.08);
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        ScheduledVignette { kind: VignetteKind::ParkCoTuong },
        ChessMovingPiece { origin: chess + Vec3::new(0.0, 0.488, 0.0) },
        Mesh3d(piece_mesh),
        MeshMaterial3d(shared_piece_mat.clone()),
        Transform::from_translation(chess + Vec3::new(0.0, 0.488, 0.0)),
    ));
    push_seated_person(&mut b_chess, chess + Vec3::new(-0.62, 0.0, 0.0), 0.0, 0.30, "#E8D9C4", "#4A4A52");
    push_seated_person(&mut b_chess, chess + Vec3::new(0.62, 0.0, 0.0), PI, 0.30, "#DCE6EE", "#363D4C");
    push_street_person(&mut b_chess, chess + Vec3::new(0.0, 0.0, -0.78), FRAC_PI_2, "#F2E2B8", "#363D4C", None);
    let chess_q = spawn_backdrop_uv_quad(
        commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, [256.0, 384.0, 256.0, 128.0],
        chess + Vec3::new(0.0, 0.45, 0.68), Vec2::new(0.68, 0.34), Quat::IDENTITY,
    );
    commands.entity(chess_q).insert(ScheduledVignette { kind: VignetteKind::ParkCoTuong });
    commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::ParkActivities, Transform::from_translation(park_center)));

    // ==================== 7. EVENING QUÁN NHẬU (`street-nhau.js`) ====================
    if let Some(f) = finder
        .find(5.4, 2.2, 2.4, true, 56.0)
        .or_else(|| finder.find(5.4, 2.2, 2.4, true, 84.0))
    {
        let rot = f.face_out_rot();
        let nh_yaw = f.out.x.atan2(f.out.y) - FRAC_PI_2;
        let clink_mesh = {
            let mut mb = StreetMeshBuilder::default();
            mb.push_cyl(Vec3::new(0.0, 0.12, 0.0), 0.036, 0.028, 0.11, 8, "#E3A12C");
            mb.push_cyl(Vec3::new(0.0, 0.18, 0.0), 0.037, 0.037, 0.015, 8, "#FFF8E8");
            ba.add_mesh(meshes, mb.build())
        };
        // 3 low blue plastic tables WITH 4 GROUND LEGS + red/blue stools + seated clinking diners
        for (ti, &tx) in [-1.5_f32, 0.0, 1.5].iter().enumerate() {
            b_nhau.push_box_rot(f.at(tx, 0.15, 0.58), Vec3::new(1.05, 0.04, 0.65), rot, "#2F6FB5");
            push_table_legs(&mut b_nhau, &f, tx, 0.15, 0.46, 0.27, 0.58, "#2F6FB5");
            b_nhau.push_cyl(f.at(tx, 0.15, 0.72), 0.11, 0.09, 0.22, 10, "#2E86DE");
            b_nhau.push_cyl(f.at(tx + 0.25, 0.18, 0.68), 0.14, 0.12, 0.12, 10, "#C9CED6");
            for (si, (dx, dz, col)) in [(-0.28_f32, -0.52_f32, "#D62F2F"), (0.28, -0.52, "#2E6FD1"), (-0.28, 0.52, "#2E6FD1"), (0.28, 0.52, "#D62F2F")].iter().enumerate() {
                b_nhau.push_cyl(f.at(tx + *dx, 0.15 + *dz, 0.20), 0.15, 0.17, 0.40, 8, col);
                if si < 2 {
                    let facing = if *dz < 0.0 { nh_yaw } else { nh_yaw + PI };
                    let dshirt = if (ti + si) % 2 == 0 { "#3F7CC4" } else { "#C77D2E" };
                    push_seated_person(&mut b_nhau, f.at(tx + *dx, 0.15 + *dz, 0.0), facing, 0.40, dshirt, "#2B2F36");
                    let cl_rot = Quat::from_rotation_y(facing);
                    commands.spawn((
                        WorldEntity,
                        BackdropEntity,
                        ScheduledVignette { kind: VignetteKind::QuanNhau },
                        NhauClinkingArm { base_rot: cl_rot, phase: (ti * 2 + si) as f32 * 0.9 },
                        Mesh3d(clink_mesh.clone()),
                        MeshMaterial3d(shared_piece_mat.clone()),
                        Transform::from_translation(f.at(tx + *dx * 0.5, 0.15 + *dz * 0.35, 0.70)).with_rotation(cl_rot),
                    ));
                }
            }
        }
        // Beer crates + charcoal grill with 4 legs smoking at end + hotpot steam + walking waiter
        b_nhau.push_box_rot(f.at(-2.45, -0.25, 0.18), Vec3::new(0.45, 0.34, 0.34), rot, "#1E9E4A");
        b_nhau.push_box_rot(f.at(-2.45, -0.25, 0.52), Vec3::new(0.45, 0.34, 0.34), rot, "#C8102E");
        b_nhau.push_box_rot(f.at(2.45, 0.45, 0.65), Vec3::new(0.75, 0.22, 0.38), rot, "#3B3F45");
        push_table_legs(&mut b_nhau, &f, 2.45, 0.45, 0.32, 0.15, 0.54, "#2B2F36");
        b_nhau.push_box_rot(f.at(2.45, 0.45, 0.78), Vec3::new(0.65, 0.04, 0.30), rot, "#FF6A24");
        // Charcoal grill smoke puffs + bubbling hotpot steam
        let smoke_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.11)));
        let smoke_mat = ba.mat_blend(materials, "#E5E7EB", 0.30, 0.9, true);
        for k in 0..3 {
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                ScheduledVignette { kind: VignetteKind::QuanNhau },
                StreetSteamPuff {
                    origin: f.at(2.45, 0.45, 0.86),
                    phase: k as f32 * 1.9,
                    rise_h: 1.05,
                },
                Mesh3d(smoke_mesh.clone()),
                MeshMaterial3d(smoke_mat.clone()),
                Transform::from_translation(f.at(2.45, 0.45, 0.90)),
            ));
        }
        // Walking quán nhậu waiter carrying a tray of chilled beer bottles
        let mut waiter_b = StreetMeshBuilder::default();
        push_street_person(&mut waiter_b, Vec3::ZERO, 0.0, "#1E9E4A", "#23262B", None);
        waiter_b.push_cyl(Vec3::new(0.24, 1.02, 0.0), 0.18, 0.18, 0.02, 8, "#C9CED6");
        waiter_b.push_cyl(Vec3::new(0.24, 1.11, -0.05), 0.028, 0.032, 0.16, 6, "#1E9E4A");
        waiter_b.push_cyl(Vec3::new(0.24, 1.11, 0.05), 0.028, 0.032, 0.16, 6, "#1E9E4A");
        let waiter_mesh = ba.add_mesh(meshes, waiter_b.build());
        commands.spawn((
            WorldEntity,
            BackdropEntity,
            ScheduledVignette { kind: VignetteKind::QuanNhau },
            NhauWaiter {
                origin: f.at(0.0, -0.68, 0.0),
                along: f.along,
                base_yaw: f.yaw,
            },
            Mesh3d(waiter_mesh),
            MeshMaterial3d(shared_piece_mat.clone()),
            Transform::from_translation(f.at(0.0, -0.68, 0.0)),
        ));
        b_nhau.push_box_rot(f.at(-1.75, 1.15, 0.75), Vec3::new(1.24, 0.62, 0.06), rot, "#1F4FA0");
        let nhau_q = spawn_backdrop_uv_quad(
            commands, meshes, ba, signs_mat.clone(), 512.0, 512.0, [0.0, 128.0, 256.0, 128.0],
            f.at(-1.75, 1.19, 0.75), Vec2::new(1.18, 0.56), rot,
        );
        commands.entity(nhau_q).insert(ScheduledVignette { kind: VignetteKind::QuanNhau });
        let bulb_mesh = ba.add_mesh(meshes, Mesh::from(Sphere::new(0.05)));
        let bulb_lin = crate::palette::srgb_hex("#FFD47A").to_linear();
        let bulb_str = if night { 2.6 } else { 0.4 };
        let bulb_mat = ba.add_material(
            materials,
            StandardMaterial {
                base_color: crate::palette::srgb_hex("#FFD47A"),
                emissive: LinearRgba::new(
                    bulb_lin.red * bulb_str,
                    bulb_lin.green * bulb_str,
                    bulb_lin.blue * bulb_str,
                    1.0,
                ),
                perceptual_roughness: 0.3,
                ..default()
            },
        );
        // 15-bulb parabolic catenary string lights overhead (`street-nhau.js`)
        let bulb_count = 15usize;
        for k in 0..bulb_count {
            let u = k as f32 / (bulb_count - 1) as f32;
            let lx = -2.45 + u * 4.90;
            let sag = 0.28 * 4.0 * u * (1.0 - u);
            commands.spawn((
                WorldEntity,
                BackdropEntity,
                ScheduledVignette { kind: VignetteKind::QuanNhau },
                NhauBulbNight,
                Mesh3d(bulb_mesh.clone()),
                MeshMaterial3d(bulb_mat.clone()),
                Transform::from_translation(f.at(lx, 0.15, 2.38 - sag)),
            ));
        }
        commands.spawn((WorldEntity, BackdropEntity, StreetCultureScene::QuanNhau, Transform::from_translation(f.origin)));
    }

    // ==================== 8. WEEKEND SHOPHOUSE RẠP CƯỚI (`street-wedding.js`) ====================
    let wed_frame = if let Some(pf) = grid.plain_fronts.first() {
        let (along, out) = match pf.dir {
            ShopDir::PosZ => (Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)),
            ShopDir::PosX => (Vec2::new(0.0, -1.0), Vec2::new(1.0, 0.0)),
        };
        SpotFrame {
            origin: Vec3::new(pf.x + out.x * 1.15, PAVE_Y, pf.z + out.y * 1.15),
            along,
            out,
            yaw: (-along.y).atan2(along.x),
        }
    } else {
        finder.find(6.0, 2.2, 2.2, true, 64.0).unwrap_or(SpotFrame {
            origin: Vec3::new(grid.sb.x0 - STREET_W - 6.0, PAVE_Y, grid.sb.z1 - 4.0),
            along: Vec2::new(1.0, 0.0),
            out: Vec2::new(0.0, 1.0),
            yaw: 0.0,
        })
    };
    let wed_rot = wed_frame.face_out_rot();
    let eave = 2.28;
    for sx in [-2.8_f32, -1.4, 1.4, 2.8] {
        for sz in [-0.95_f32, 0.95] {
            b_wed.push_cyl(wed_frame.at(sx, sz, eave * 0.5), 0.035, 0.035, eave, 8, "#F4F1EA");
        }
    }
    // Pitched gable 48-pleat marquee canopy (front & rear pitched slopes meeting at ridge)
    for &(slope_z, pitch) in &[(-0.48_f32, -0.26_f32), (0.48, 0.26)] {
        let slope_rot = wed_rot * Quat::from_rotation_x(pitch);
        for k in 0..24 {
            let px = -3.0 + (k as f32 + 0.5) * (6.0 / 24.0);
            let col = if k % 2 == 0 { "#F7C6D3" } else { "#FFFFFF" };
            b_wed.push_box_rot(wed_frame.at(px, slope_z, eave + 0.22), Vec3::new(6.0 / 24.0, 0.04, 1.08), slope_rot, col);
        }
    }
    // Ridge beam + crimson/gold 囍 double-happiness crest emblem above floral arch
    b_wed.push_box_rot(wed_frame.at(0.0, 0.0, eave + 0.36), Vec3::new(6.1, 0.07, 0.07), wed_rot, "#E0B23F");
    for ez in [-0.98_f32, 0.98] {
        b_wed.push_box_rot(wed_frame.at(0.0, ez, eave - 0.03), Vec3::new(6.1, 0.07, 0.04), wed_rot, "#E0B23F");
    }
    b_wed.push_cyl_rot(wed_frame.at(0.0, 1.15, 2.74), 0.24, 0.24, 0.04, 12, wed_rot * Quat::from_rotation_x(FRAC_PI_2), "#C8102E");
    for gx in [-0.07_f32, 0.07] {
        b_wed.push_box_rot(wed_frame.at(gx, 1.18, 2.74), Vec3::new(0.04, 0.26, 0.02), wed_rot, "#FFD24A");
    }
    b_wed.push_box_rot(wed_frame.at(0.0, 1.18, 2.78), Vec3::new(0.24, 0.04, 0.02), wed_rot, "#FFD24A");
    b_wed.push_box_rot(wed_frame.at(0.0, 1.18, 2.70), Vec3::new(0.24, 0.04, 0.02), wed_rot, "#FFD24A");
    // Floral arch + "LỄ VU QUY" sign
    for sx in [-1.15_f32, 1.15] {
        b_wed.push_cyl(wed_frame.at(sx, 1.05, 1.15), 0.14, 0.16, 2.30, 8, "#F7C6D3");
    }
    b_wed.push_box_rot(wed_frame.at(0.0, 1.05, 2.35), Vec3::new(2.55, 0.34, 0.24), wed_rot, "#E8476A");
    for k in -4..=4 {
        let fc = if k % 2 == 0 { "#FFFFFF" } else { "#FFE3EA" };
        b_wed.push_sphere(wed_frame.at(k as f32 * 0.28, 1.14, 2.50), Vec3::splat(0.14), fc);
    }
    let wed_q = spawn_backdrop_uv_quad(
        commands, meshes, ba, signs_mat, 512.0, 512.0, [256.0, 128.0, 256.0, 128.0],
        wed_frame.at(0.0, 1.19, 2.35), Vec2::new(1.75, 0.56), wed_rot,
    );
    commands.entity(wed_q).insert(ScheduledVignette { kind: VignetteKind::StreetWedding });
    // 4 ribboned banquet tables + feast platters + white/pink-sash chairs + bride, groom & guests
    for tx in [-2.0_f32, -0.7, 0.7, 2.0] {
        b_wed.push_cyl(wed_frame.at(tx, 0.0, 0.38), 0.46, 0.48, 0.76, 12, "#E8476A");
        b_wed.push_cyl(wed_frame.at(tx, 0.0, 0.77), 0.47, 0.47, 0.02, 12, "#FFF4F7");
        // Feast centerpiece & banquet dishes
        b_wed.push_cyl(wed_frame.at(tx, 0.0, 0.80), 0.13, 0.11, 0.04, 10, "#E0B23F");
        b_wed.push_cyl(wed_frame.at(tx - 0.18, 0.14, 0.795), 0.09, 0.08, 0.025, 8, "#FFFFFF");
        b_wed.push_cyl(wed_frame.at(tx + 0.18, -0.14, 0.795), 0.09, 0.08, 0.025, 8, "#FFFFFF");
        for &(cx, cz) in &[(-0.56_f32, 0.0_f32), (0.56, 0.0)] {
            b_wed.push_box_rot(wed_frame.at(tx + cx, cz, 0.24), Vec3::new(0.28, 0.48, 0.28), wed_rot, "#FAFAFA");
            b_wed.push_box_rot(wed_frame.at(tx + cx * 1.16, cz, 0.52), Vec3::new(0.06, 0.10, 0.30), wed_rot, "#E86A92");
        }
    }
    push_street_person(&mut b_wed, wed_frame.at(-0.22, 0.72, 0.0), wed_frame.yaw, "#FFFFFF", "#FFFFFF", None);
    push_street_person(&mut b_wed, wed_frame.at(0.22, 0.72, 0.0), wed_frame.yaw, "#1F2430", "#1F2430", None);
    push_street_person(&mut b_wed, wed_frame.at(-1.35, 0.25, 0.0), wed_frame.yaw, "#C8102E", "#FAFAFA", None);
    push_street_person(&mut b_wed, wed_frame.at(1.35, 0.25, 0.0), wed_frame.yaw, "#E0B23F", "#FAFAFA", None);
    // White VF8 bridal car with 22-bloom rose heart on bonnet + pink wing-mirror ribbons
    b_wed.push_box_rot(wed_frame.at(0.0, 2.25, 0.58), Vec3::new(3.2, 0.56, 1.48), wed_rot, "#F7F8FA");
    b_wed.push_box_rot(wed_frame.at(-0.2, 2.25, 1.08), Vec3::new(1.75, 0.46, 1.36), wed_rot, "#23303E");
    for k in 0..22 {
        let a = (k as f32 / 22.0) * TAU;
        let hx = 16.0 * a.sin().powi(3);
        let hz = 13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos();
        let fc = if k % 3 == 0 { "#FFFFFF" } else { "#E8476A" };
        b_wed.push_sphere(wed_frame.at(1.12 - hz * 0.011, 2.25 + hx * 0.011, 0.89), Vec3::splat(0.045), fc);
    }
    for s in [-0.72_f32, 0.72] {
        b_wed.push_bar(wed_frame.at(1.42, 2.25, 0.76), wed_frame.at(0.55, 2.25 + s, 0.92), 0.018, 4, "#F28FA8");
    }
    commands.spawn((
        WorldEntity,
        BackdropEntity,
        StreetCultureScene::WeddingTent,
        Transform::from_translation(wed_frame.origin).with_rotation(wed_rot),
    ));

    let mat = ba.mat(materials, "#FFFFFF", 0.72, 0.08);
    spawn_scheduled_mesh(b, None, commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_csgt, Some(VignetteKind::CsgtCheckpoint), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_morning, Some(VignetteKind::MorningXoi), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_lunar, Some(VignetteKind::LunarVotive), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_duong_sinh, Some(VignetteKind::ParkDuongSinh), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_badminton, Some(VignetteKind::ParkBadminton), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_dacau, Some(VignetteKind::ParkDaCau), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_kids, Some(VignetteKind::ParkKids), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_chess, Some(VignetteKind::ParkCoTuong), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_nhau, Some(VignetteKind::QuanNhau), commands, meshes, ba, mat.clone());
    spawn_scheduled_mesh(b_wed, Some(VignetteKind::StreetWedding), commands, meshes, ba, mat);
}

#[allow(clippy::type_complexity)]
#[derive(SystemParam)]
pub struct ScenesBAnimParams<'w, 's> {
    clock_override: Option<Res<'w, StreetClockOverride>>,
    life: Option<Res<'w, OfficeLifeState>>,
    sfx: Option<ResMut<'w, SfxEngine>>,
    vis_set: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, (&'static ScheduledVignette, &'static mut Visibility)>,
            Query<'w, 's, &'static mut Visibility, With<CsgtBreathalyzer>>,
        ),
    >,
    tf_set_a: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, (&'static LunarFlame, &'static mut Transform)>,
            Query<'w, 's, (&'static HammockSway, &'static mut Transform)>,
            Query<'w, 's, (&'static ParkShuttle, &'static mut Transform)>,
            Query<'w, 's, (&'static ChessMovingPiece, &'static mut Transform)>,
            Query<'w, 's, (&'static NhauClinkingArm, &'static mut Transform)>,
            Query<'w, 's, (&'static CsgtOfficerArm, &'static mut Transform)>,
            Query<'w, 's, (&'static CsgtPulledRider, &'static mut Transform)>,
            Query<'w, 's, (&'static CsgtBeaconStrobe, &'static mut Transform)>,
        ),
    >,
}

#[allow(clippy::type_complexity)]
#[derive(SystemParam)]
pub struct ScenesBPropsAnimParams<'w, 's> {
    clock_override: Option<Res<'w, StreetClockOverride>>,
    life: Option<Res<'w, OfficeLifeState>>,
    sfx: Option<ResMut<'w, SfxEngine>>,
    tf_set_b: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, (&'static StreetSteamPuff, &'static mut Transform)>,
            Query<'w, 's, (&'static StreetFixer, &'static mut Transform)>,
            Query<'w, 's, (&'static LunarPaperFeeder, &'static mut Transform)>,
            Query<'w, 's, (&'static DuongSinhArm, &'static mut Transform)>,
            Query<'w, 's, (&'static NhauWaiter, &'static mut Transform)>,
            Query<'w, 's, (&'static StreetCultureScene, &'static Transform)>,
            Query<'w, 's, (&'static CityVehicle, &'static Transform)>,
        ),
    >,
}

/// Zero-allocation Update system animating all scheduled cultural street modules & 8-step CSGT choreography.
pub fn animate_street_scenes_b_system(
    time: Res<Time>,
    mut csgt: ResMut<CsgtCheckpointState>,
    mut p: ScenesBAnimParams,
    mut last_clink_bucket: Local<u32>,
) {
    let dt = time.delta_secs();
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
    let (city, raining) = p
        .life
        .as_deref()
        .map(|l| {
            let c = if l.weather_city.is_empty() {
                "hn"
            } else {
                l.weather_city.as_str()
            };
            (c.to_owned(), l.rain_intensity > 0.05)
        })
        .unwrap_or_else(|| ("hn".to_owned(), false));

    for (sv, mut vis) in &mut p.vis_set.p0() {
        *vis = if VignetteSchedule::is_active_with_weather(
            sv.kind, hour, weekday, is_lunar, &city, raining,
        ) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    let csgt_active = !p.tf_set_a.p5().is_empty()
        && VignetteSchedule::is_active_with_weather(
            VignetteKind::CsgtCheckpoint,
            hour,
            weekday,
            is_lunar,
            &city,
            raining,
        );
    if csgt.step_with_shift(dt, csgt_active) {
        if let Some(sfx) = p.sfx.as_deref_mut() {
            sfx.play_sfx(SfxKind::Whistle);
        }
    }

    for (fl, mut tf) in &mut p.tf_set_a.p0() {
        let s = (0.75 + 0.35 * (t * 9.5 + fl.phase).sin() + 0.15 * (t * 21.0 + fl.phase * 2.0).sin()).max(0.35);
        tf.scale = Vec3::new(fl.base_scale.x, fl.base_scale.y * s, fl.base_scale.z);
        tf.rotation = Quat::from_rotation_z((t * 5.2 + fl.phase).sin() * 0.22);
    }
    for (h, mut tf) in &mut p.tf_set_a.p1() {
        tf.rotation = h.base_rot * Quat::from_rotation_x((t * 1.4).sin() * 0.16);
    }
    for (sh, mut tf) in &mut p.tf_set_a.p2() {
        let u = (t * sh.speed).sin() * 0.5 + 0.5;
        let pt = sh.a.lerp(sh.b, u);
        let arc = 4.0 * u * (1.0 - u) * sh.peak;
        tf.translation = Vec3::new(pt.x, pt.y + arc, pt.z);
    }
    // 44-move canonical cờ tướng sequence stepping smoothly from move to move
    for (cp, mut tf) in &mut p.tf_set_a.p3() {
        let move_f = (t * 0.45).rem_euclid(CO_TUONG_MOVES.len() as f32);
        let idx = move_f.floor() as usize % CO_TUONG_MOVES.len();
        let next_idx = (idx + 1) % CO_TUONG_MOVES.len();
        let u = move_f.fract();
        let sq = 0.044_f32;
        let (r0, f0) = CO_TUONG_MOVES[idx];
        let (r1, f1) = CO_TUONG_MOVES[next_idx];
        let r = r0 as f32 + (r1 - r0) as f32 * u;
        let fl = f0 as f32 + (f1 - f0) as f32 * u;
        tf.translation = cp.origin + Vec3::new((r - 4.5) * sq, (PI * u).sin() * 0.045, (fl - 4.0) * sq);
    }
    let nhau_active = VignetteSchedule::is_active_with_weather(
        VignetteKind::QuanNhau,
        hour,
        weekday,
        is_lunar,
        &city,
        raining,
    );
    let mut clink_peak = false;
    for (arm, mut tf) in &mut p.tf_set_a.p4() {
        let toast = ((t * 0.65 + arm.phase).sin().max(0.0)).powi(2);
        if toast > 0.92 {
            clink_peak = true;
        }
        tf.rotation = arm.base_rot * Quat::from_rotation_z(toast * 0.45);
    }
    if nhau_active && clink_peak {
        let bucket = (t / 6.0).floor() as u32;
        if bucket != *last_clink_bucket {
            *last_clink_bucket = bucket;
            if let Some(sfx) = p.sfx.as_deref_mut() {
                sfx.play_sfx(SfxKind::Clink);
            }
        }
    }

    let u = (csgt.step_elapsed / csgt.step.duration_secs().max(0.1)).clamp(0.0, 1.0);
    let arm_pitch = match csgt.step {
        CsgtStep::SignalPullOver => -2.2,
        CsgtStep::SaluteExplain => -1.8,
        CsgtStep::WriteBienBan => -0.7 + (t * 6.0).sin() * 0.08,
        _ => -0.1,
    };
    for (oa, mut tf) in &mut p.tf_set_a.p5() {
        tf.rotation = oa.base_rot * Quat::from_rotation_x(arm_pitch);
    }
    let show_wand = csgt_active && csgt.step == CsgtStep::BreathalyzerTest;
    for mut vis in &mut p.vis_set.p1() {
        *vis = if show_wand { Visibility::Inherited } else { Visibility::Hidden };
    }
    for (rd, mut tf) in &mut p.tf_set_a.p6() {
        if !csgt_active {
            tf.scale = Vec3::ZERO;
            continue;
        }
        match csgt.step {
            CsgtStep::IdleScan => {
                tf.scale = Vec3::ZERO;
            }
            CsgtStep::SignalPullOver | CsgtStep::RiderSlows => {
                tf.scale = Vec3::ONE;
                tf.translation = rd.bay_pos + Vec3::new(-4.5 * (1.0 - u), 0.0, 0.0);
                tf.rotation = Quat::from_rotation_y(rd.yaw);
            }
            CsgtStep::ReleaseResume => {
                tf.scale = Vec3::ONE;
                tf.translation = rd.bay_pos + Vec3::new(5.5 * u, 0.0, 0.0);
                tf.rotation = Quat::from_rotation_y(rd.yaw);
            }
            _ => {
                tf.scale = Vec3::ONE;
                tf.translation = rd.bay_pos;
                tf.rotation = Quat::from_rotation_y(rd.yaw);
            }
        }
    }
    let strobe_flip = ((t * 4.0).floor() as u32) % 2 == 0;
    for (st, mut tf) in &mut p.tf_set_a.p7() {
        let on = if st.is_red { strobe_flip } else { !strobe_flip };
        tf.scale = Vec3::splat(if on { 1.35 } else { 0.85 });
    }
}

/// Companion system for secondary vignette props (steam/smoke, fixer, lunar feeder, dưỡng sinh arms,
/// nhậu waiter) and live passing-scooter CSGT violator pull-over (separate system avoids Bevy B0001).
pub fn animate_street_scenes_b_props_system(
    time: Res<Time>,
    mut csgt: ResMut<CsgtCheckpointState>,
    mut p: ScenesBPropsAnimParams,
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
    let (city, raining) = p
        .life
        .as_deref()
        .map(|l| {
            let c = if l.weather_city.is_empty() {
                "hn"
            } else {
                l.weather_city.as_str()
            };
            (c.to_owned(), l.rain_intensity > 0.05)
        })
        .unwrap_or_else(|| ("hn".to_owned(), false));

    for (scene, tf) in &p.tf_set_b.p5() {
        if *scene == StreetCultureScene::CsgtCheckpoint {
            csgt.checkpoint_pos = tf.translation;
            break;
        }
    }
    let csgt_active = VignetteSchedule::is_active_with_weather(
        VignetteKind::CsgtCheckpoint,
        hour,
        weekday,
        is_lunar,
        &city,
        raining,
    );
    if csgt_active && csgt.step == CsgtStep::IdleScan && csgt.step_elapsed > 1.5 {
        let cp = csgt.checkpoint_pos;
        let mut violator_hit = false;
        for (veh, vtf) in &p.tf_set_b.p6() {
            if !veh.is_siren && vtf.translation.distance_squared(cp) < 12.0 * 12.0 {
                violator_hit = true;
                break;
            }
        }
        if violator_hit {
            let code = if hour >= 20.5 {
                match csgt.stop_index % 3 {
                    0 => "alc1",
                    1 => "alc2",
                    _ => "alc3",
                }
            } else {
                match csgt.stop_index % 4 {
                    0 => "helmet",
                    1 => "three",
                    2 => "phone",
                    _ => "red",
                }
            };
            csgt.pull_over_violator("", code, None);
            if let Some(sfx) = p.sfx.as_deref_mut() {
                sfx.play_sfx(SfxKind::Whistle);
            }
        }
    }

    for (sp, mut tf) in &mut p.tf_set_b.p0() {
        let cyc = (t * 0.55 + sp.phase).rem_euclid(1.0);
        let drift_x = (t * 1.4 + sp.phase).sin() * 0.08 * cyc;
        tf.translation = sp.origin + Vec3::new(drift_x, cyc * sp.rise_h, 0.0);
        tf.scale = Vec3::splat(0.55 + cyc * 0.95);
    }
    for (fx, mut tf) in &mut p.tf_set_b.p1() {
        let bob = (t * 4.2).sin() * 0.03;
        tf.translation = fx.base_pos + Vec3::new(0.0, bob.abs(), 0.0);
        tf.rotation = fx.base_rot * Quat::from_rotation_x(bob * 1.8);
    }
    for (fd, mut tf) in &mut p.tf_set_b.p2() {
        tf.rotation = fd.base_rot * Quat::from_rotation_x((t * 1.8).sin() * 0.18);
    }
    for (da, mut tf) in &mut p.tf_set_b.p3() {
        let lift = ((t * 0.85 + da.phase).sin() * 0.5 + 0.5) * 1.35;
        tf.rotation = da.base_rot * Quat::from_rotation_z(lift);
    }
    for (w, mut tf) in &mut p.tf_set_b.p4() {
        let offset = (t * 0.42).sin() * 1.85;
        tf.translation = w.origin + Vec3::new(w.along.x * offset, 0.0, w.along.y * offset);
        let dir_flip = if (t * 0.42).cos() >= 0.0 { 0.0 } else { PI };
        tf.rotation = Quat::from_rotation_y(w.base_yaw + dir_flip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrops::BackdropEntity;
    use crate::layout::{LayoutSpec, OfficeLayout};
    use crate::street::city_grid::spawn_city_grid;

    #[test]
    fn scenes_b_spawns_all_8_cultural_street_modules_and_purges_zero_leaks() {
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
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
                        let signs_mat = ba.mat(&mut mats, "#FFFFFF", 0.5, 0.0);
                        spawn_street_scenes_b(&mut cmds, &mut meshes, &mut mats, &mut ba, &grid, &mut finder, signs_mat, false);
                    });
                });
            });
        });
        world.flush();

        let kinds: Vec<StreetCultureScene> = world.query::<&StreetCultureScene>().iter(&world).copied().collect();
        for expected in [
            StreetCultureScene::CsgtCheckpoint,
            StreetCultureScene::MorningVendors,
            StreetCultureScene::XeOmHammock,
            StreetCultureScene::BarberRepair,
            StreetCultureScene::LunarVotive,
            StreetCultureScene::ParkActivities,
            StreetCultureScene::QuanNhau,
            StreetCultureScene::WeddingTent,
        ] {
            assert!(kinds.contains(&expected), "missing street culture scene {expected:?}");
        }
        assert!(world.query::<&LunarFlame>().iter(&world).count() >= 3);
        assert!(world.query::<&HammockSway>().iter(&world).count() >= 1);
        assert!(world.query::<&ParkShuttle>().iter(&world).count() >= 1);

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
    fn hanoi_lez_only_spawns_in_hn_wedding_only_on_weekends_and_csgt_advances_8_steps() {
        assert!(VignetteSchedule::is_active(VignetteKind::HanoiLezSign, 10.0, Weekday::Mon, false, "hn"));
        assert!(!VignetteSchedule::is_active(VignetteKind::HanoiLezSign, 10.0, Weekday::Mon, false, "sgn"));
        assert!(!VignetteSchedule::is_active(VignetteKind::HanoiLezSign, 10.0, Weekday::Mon, false, "hcm"));
        assert!(!VignetteSchedule::is_active(VignetteKind::StreetWedding, 11.0, Weekday::Wed, false, "sgn"));
        assert!(VignetteSchedule::is_active(VignetteKind::StreetWedding, 11.0, Weekday::Sat, false, "sgn"));
        assert!(VignetteSchedule::is_active(VignetteKind::StreetWedding, 11.0, Weekday::Sun, false, "sgn"));
        assert!(VignetteSchedule::is_active(VignetteKind::MorningXoi, 7.0, Weekday::Tue, false, "sgn"));
        assert!(!VignetteSchedule::is_active(VignetteKind::MorningXoi, 14.0, Weekday::Tue, false, "sgn"));
        assert!(VignetteSchedule::is_active(VignetteKind::QuanNhau, 19.5, Weekday::Fri, false, "hcm"));
        assert!(!VignetteSchedule::is_active(VignetteKind::QuanNhau, 10.0, Weekday::Fri, false, "hcm"));
        assert!(VignetteSchedule::is_active(VignetteKind::LunarVotive, 8.0, Weekday::Thu, true, "hcm"));
        assert!(!VignetteSchedule::is_active(VignetteKind::LunarVotive, 8.0, Weekday::Thu, false, "hcm"));

        let mut csgt = CsgtCheckpointState::default();
        assert_eq!(csgt.step, CsgtStep::IdleScan);
        let mut visited = vec![csgt.step];
        for _ in 0..8 {
            let dur = csgt.step.duration_secs();
            csgt.advance(dur + 0.05);
            visited.push(csgt.step);
        }
        assert_eq!(
            visited,
            vec![
                CsgtStep::IdleScan,
                CsgtStep::SignalPullOver,
                CsgtStep::RiderSlows,
                CsgtStep::SaluteExplain,
                CsgtStep::BreathalyzerTest,
                CsgtStep::WriteBienBan,
                CsgtStep::SignOrImpound,
                CsgtStep::ReleaseResume,
                CsgtStep::IdleScan,
            ]
        );
        assert!(!csgt.plate.is_empty());
        assert!(!csgt.active_offence.law_clause.is_empty());
        assert!(csgt.active_offence.fine_min_k > 0);
    }

    #[test]
    fn hanoi_lez_city_gate_and_three_backdrop_switches_purge_zero_leaks() {
        use crate::backdrops::{BackdropKind, spawn_backdrop, unload_backdrop};
        use crate::palette::WorldPalette;
        use station_canvas2d::{BrandRegistry, FontEngine};
        use std::path::PathBuf;

        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let spec = LayoutSpec::for_layout(OfficeLayout::Pro);
        let mut fonts = FontEngine::from_assets_dir(&assets_dir);
        let mut brands = BrandRegistry::new(assets_dir);

        let mut world = World::new();
        let mut init_meshes = Assets::<Mesh>::default();
        let pal = WorldPalette::new(&mut init_meshes);
        let base_mesh_count = init_meshes.len();
        world.insert_resource(pal);
        world.insert_resource(init_meshes);
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(BackdropAssets::default());

        let run_backdrop = |w: &mut World,
                            kind: BackdropKind,
                            city: &str,
                            fonts: &mut FontEngine,
                            brands: &mut BrandRegistry| {
            let ents: Vec<Entity> = w.query_filtered::<Entity, With<BackdropEntity>>().iter(w).collect();
            for e in ents {
                w.despawn(e);
            }
            w.resource_scope(|w, mut ba: Mut<BackdropAssets>| {
                w.resource_scope(|w, mut meshes: Mut<Assets<Mesh>>| {
                    w.resource_scope(|w, mut mats: Mut<Assets<StandardMaterial>>| {
                        let mut imgs = w.resource_mut::<Assets<Image>>();
                        ba.purge(&mut meshes, &mut mats, &mut imgs);
                    });
                });
            });
            w.resource_scope(|w, mut pal: Mut<WorldPalette>| {
                w.resource_scope(|w, mut meshes: Mut<Assets<Mesh>>| {
                    w.resource_scope(|w, mut mats: Mut<Assets<StandardMaterial>>| {
                        w.resource_scope(|w, mut imgs: Mut<Assets<Image>>| {
                            w.resource_scope(|w, mut ba: Mut<BackdropAssets>| {
                                let mut cmds = w.commands();
                                spawn_backdrop(
                                    &mut cmds,
                                    &mut pal,
                                    &mut meshes,
                                    &mut mats,
                                    &mut imgs,
                                    &mut ba,
                                    brands,
                                    fonts,
                                    &spec,
                                    kind,
                                    false,
                                    city,
                                    32.0,
                                );
                            });
                        });
                    });
                });
            });
            w.flush();
        };

        // City = "hn" MUST spawn StreetHanoiLezSign + StreetPickleFence + 4 PicklePlayerPaddle
        run_backdrop(&mut world, BackdropKind::City, "hn", &mut fonts, &mut brands);
        assert_eq!(world.query::<&crate::street::scenes_a::StreetHanoiLezSign>().iter(&world).count(), 1);
        assert_eq!(world.query::<&crate::street::scenes_a::StreetPickleFence>().iter(&world).count(), 1);
        assert_eq!(world.query::<&crate::street::scenes_a::PicklePlayerPaddle>().iter(&world).count(), 4);

        // Switch -> Beach -> City("hcm") -> Countryside -> City("hn")
        run_backdrop(&mut world, BackdropKind::Beach, "hcm", &mut fonts, &mut brands);
        run_backdrop(&mut world, BackdropKind::City, "hcm", &mut fonts, &mut brands);
        assert_eq!(world.query::<&crate::street::scenes_a::StreetHanoiLezSign>().iter(&world).count(), 0);
        run_backdrop(&mut world, BackdropKind::Countryside, "hn", &mut fonts, &mut brands);
        run_backdrop(&mut world, BackdropKind::City, "hn", &mut fonts, &mut brands);

        // Final unload cleanly purges every GPU asset
        let ents: Vec<Entity> = world.query_filtered::<Entity, With<BackdropEntity>>().iter(&world).collect();
        for e in ents {
            world.despawn(e);
        }
        world.resource_scope(|w, mut ba: Mut<BackdropAssets>| {
            w.resource_scope(|w, mut meshes: Mut<Assets<Mesh>>| {
                w.resource_scope(|w, mut mats: Mut<Assets<StandardMaterial>>| {
                    let mut imgs = w.resource_mut::<Assets<Image>>();
                    ba.purge(&mut meshes, &mut mats, &mut imgs);
                });
            });
        });
        assert_eq!(world.resource::<Assets<Mesh>>().len(), base_mesh_count);
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 0);
        assert_eq!(world.resource::<Assets<Image>>().len(), 0);
        let _ = unload_backdrop;
    }

    #[test]
    fn rain_hides_outdoor_park_nhau_pickle_and_csgt_shifts() {
        // Dry schedule checks
        assert!(VignetteSchedule::is_active_with_weather(
            VignetteKind::ParkBadminton, 17.5, Weekday::Wed, false, "hcm", false
        ));
        assert!(VignetteSchedule::is_active_with_weather(
            VignetteKind::QuanNhau, 19.5, Weekday::Fri, false, "hcm", false
        ));
        assert!(VignetteSchedule::is_active_with_weather(
            VignetteKind::Pickleball, 18.0, Weekday::Thu, false, "hcm", false
        ));
        assert!(VignetteSchedule::is_active_with_weather(
            VignetteKind::CsgtCheckpoint, 8.5, Weekday::Mon, false, "hn", false
        ));
        assert!(VignetteSchedule::is_active_with_weather(
            VignetteKind::CsgtCheckpoint, 22.0, Weekday::Fri, false, "hn", false
        ));
        assert!(!VignetteSchedule::is_active_with_weather(
            VignetteKind::CsgtCheckpoint, 13.0, Weekday::Mon, false, "hn", false
        ));

        // Rain MUST hide all rain-sensitive outdoor scenes & pack up CSGT shifts
        for (kind, hour) in [
            (VignetteKind::MorningXoi, 7.0),
            (VignetteKind::ParkDuongSinh, 6.0),
            (VignetteKind::ParkBadminton, 17.5),
            (VignetteKind::ParkDaCau, 17.5),
            (VignetteKind::ParkKids, 17.5),
            (VignetteKind::ParkCoTuong, 16.0),
            (VignetteKind::QuanNhau, 19.5),
            (VignetteKind::Pickleball, 18.0),
            (VignetteKind::CsgtCheckpoint, 8.5),
            (VignetteKind::LunarVotive, 8.0),
        ] {
            assert!(
                !VignetteSchedule::is_active_with_weather(kind, hour, Weekday::Fri, true, "hn", true),
                "rain must hide outdoor vignette {kind:?} at {hour}h"
            );
        }
        // Indoor Korean Photo Studio stays open during rain in business hours
        assert!(VignetteSchedule::is_active_with_weather(
            VignetteKind::PhotoStudio, 15.0, Weekday::Wed, false, "hcm", true
        ));
        // Ho Ngoc Duc lunar calendar: 2026-02-17 = Mùng 1 Tết (day 1), 2026-03-03 = Rằm (day 15)
        assert_eq!(vn_lunar_day(NaiveDate::from_ymd_opt(2026, 2, 17).unwrap()), 1);
        assert!(is_vn_lunar_1_or_15(NaiveDate::from_ymd_opt(2026, 2, 17).unwrap()));
        assert_eq!(vn_lunar_day(NaiveDate::from_ymd_opt(2026, 3, 3).unwrap()), 15);
        assert!(is_vn_lunar_1_or_15(NaiveDate::from_ymd_opt(2026, 3, 3).unwrap()));
        assert!(!is_vn_lunar_1_or_15(NaiveDate::from_ymd_opt(2026, 2, 20).unwrap()));
    }

    #[test]
    fn csgt_pulls_over_violator_and_advances_8_step_ticket_state() {
        let mut csgt = CsgtCheckpointState::default();
        assert_eq!(csgt.step, CsgtStep::IdleScan);
        assert_eq!(csgt.whistle_count, 0);

        // Pulling over a real alcohol violator transitions immediately to SignalPullOver with Decree 168 details
        csgt.pull_over_violator("59-X1 888.99", "alc2", Some("Trần Văn Bình".to_owned()));
        assert_eq!(csgt.step, CsgtStep::SignalPullOver);
        assert_eq!(csgt.plate, "59-X1 888.99");
        assert_eq!(csgt.rider_name, "Trần Văn Bình");
        assert_eq!(csgt.active_offence.code, "alc2");
        assert_eq!(csgt.active_offence.points_deducted, 10);
        assert_eq!(csgt.active_offence.impound_days, 7);
        assert_eq!(csgt.whistle_count, 1);

        // Step through remaining 7 stages to ReleaseResume -> IdleScan and verify impound tally
        let mut steps = vec![csgt.step];
        for _ in 0..7 {
            let dur = csgt.step.duration_secs();
            csgt.step_with_shift(dur + 0.05, true);
            steps.push(csgt.step);
        }
        assert_eq!(
            steps,
            vec![
                CsgtStep::SignalPullOver,
                CsgtStep::RiderSlows,
                CsgtStep::SaluteExplain,
                CsgtStep::BreathalyzerTest,
                CsgtStep::WriteBienBan,
                CsgtStep::SignOrImpound,
                CsgtStep::ReleaseResume,
                CsgtStep::IdleScan,
            ]
        );
        assert_eq!(csgt.impounded_count, 1);

        // Rain / off-shift packs up checkpoint immediately
        csgt.pull_over_violator("29-B2 123.45", "red", None);
        assert_eq!(csgt.step, CsgtStep::SignalPullOver);
        assert!(!csgt.step_with_shift(0.5, false));
        assert!(!csgt.on_duty);
        assert_eq!(csgt.step, CsgtStep::IdleScan);
    }
}
