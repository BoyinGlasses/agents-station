//! Office leisure game routines ported from Golden Oracle `src/office/people/`:
//! - `billiards.js`: 2-player pool match with `PropKind::Cue` and ball break shots
//! - `foosball.js`: 2-player foosball rally on opposite sides of the lounge table
//! - `gaming.js`: Lounge sofa console gaming with `PropKind::Gamepad`
//! - `karaoke.js` + `karaoke-songs.js`: Authentic 4-track Vietnamese/English karaoke booth + 0–100 score

use crate::cast::{
    ActiveRoutine, CastClock, CastEvents, RoutineCoordinator, RoutineKind, is_worker_recalled,
    is_worker_resting, return_arrive_anim, sync_home_lifecycle, sync_lazy_prop,
};
use crate::chibi::{ChibiWorker, WorkerAnim};
use crate::chibi_meshes::ChibiMeshCache;
use crate::chibi_props::{ActivePropEntity, PropKind};
use crate::interact::PropActivated;
use crate::nav::{NavGraph, face_to};
use crate::palette::WorldPalette;
use crate::people::{LiveSessionWorker, NavWalker, SubagentWorker, WorkerLifecycle};
use crate::props_detail::leisure::{BilliardsBall, BilliardsTable, KaraokeBooth};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongMood {
    Major,
    Minor,
}

#[derive(Debug, Clone, Copy)]
pub struct KaraokeSong {
    pub id: &'static str,
    pub mood: SongMood,
    pub beat_secs: f32,
    pub base_midi: u8,
    pub title_vi: &'static str,
    pub title_en: &'static str,
    pub lyrics_vi: [&'static str; 6],
    pub lyrics_en: [&'static str; 6],
}

/// Exact 4 original office tracks from `d:\mystation\my-station\src\office\people\karaoke-songs.js`.
pub const KARAOKE_SONGS: [KaraokeSong; 4] = [
    KaraokeSong {
        id: "deploy",
        mood: SongMood::Minor,
        beat_secs: 0.50,
        base_midi: 57,
        title_vi: "Deploy lúc nửa đêm",
        title_en: "Deploying at Midnight",
        lyrics_vi: [
            "Đêm nay phố vắng em ngồi một mình",
            "Màn hình xanh ngắt cà phê đã nguội",
            "Tay em run run bấm nút deploy",
            "Cầu cho mọi thứ chạy ngon chạy êm",
            "Ơi con bug nhỏ đừng về đêm nay",
            "Để em ngủ yên đến sáng mai",
        ],
        lyrics_en: [
            "Late at night the street is empty, here I sit alone",
            "Screen is glowing blue, my coffee has gone cold",
            "Trembling hands, I press deploy",
            "Pray it all runs smooth and right",
            "Little bug, oh please don’t come tonight",
            "Let me sleep until the morning light",
        ],
    },
    KaraokeSong {
        id: "monday",
        mood: SongMood::Major,
        beat_secs: 0.38,
        base_midi: 55,
        title_vi: "Thứ Hai đầu tuần",
        title_en: "Monday Morning",
        lyrics_vi: [
            "Sáng thứ Hai em mở máy lên",
            "Ly cà phê sữa đá trên bàn",
            "Test đỏ rồi xanh xanh rồi lại đỏ",
            "Sửa hoài không xong em vẫn cười",
            "Commit một cái push lên thật nhanh",
            "Tuần này chắc chắn sẽ thật vui",
        ],
        lyrics_en: [
            "Monday morning, I switch on my screen",
            "Iced milk coffee on my desk",
            "Tests go red, then green, then red again",
            "Still not fixed, but still I smile",
            "Commit it now and push it fast",
            "This week is going to be fun",
        ],
    },
    KaraokeSong {
        id: "friday",
        mood: SongMood::Major,
        beat_secs: 0.40,
        base_midi: 57,
        title_vi: "Chiều thứ Sáu",
        title_en: "Friday Afternoon",
        lyrics_vi: [
            "Chiều thứ Sáu nắng vàng ngoài phố",
            "Trà sữa về rồi cả phòng ơi",
            "Bánh tráng trộn cay cay ngon quá",
            "Ngồi bên nhau kể chuyện tuần qua",
            "Mai cuối tuần mình đi chơi nhé",
            "Code để thứ Hai tính sau",
        ],
        lyrics_en: [
            "Friday afternoon, the sun is gold outside",
            "Milk tea is here, come on, everyone",
            "Spicy rice paper salad, so good",
            "Sitting close, we talk about the week",
            "The weekend’s here, let’s go out and play",
            "The code can wait till Monday comes",
        ],
    },
    KaraokeSong {
        id: "limit",
        mood: SongMood::Minor,
        beat_secs: 0.48,
        base_midi: 52,
        title_vi: "Hết lượt Claude",
        title_en: "Out of Claude",
        lyrics_vi: [
            "Năm tiếng trôi qua Claude đã mệt rồi",
            "Em ra pantry ngồi nhìn đồng hồ",
            "Đếm từng phút một mong lượt quay về",
            "Ly trà đã cạn mà vẫn chưa xong",
            "Bao giờ đặt lại mình lại cùng nhau",
            "Viết tiếp những dòng code còn dang dở",
        ],
        lyrics_en: [
            "Five hours gone, and Claude is tired now",
            "I sit in the pantry watching the clock",
            "Counting every minute till it comes back",
            "My tea is gone, the work’s not done",
            "When it resets, we’ll be back together",
            "Writing the lines of code we left behind",
        ],
    },
];

impl KaraokeSong {
    /// Full vocal phrase duration in seconds (`4` intro beats + every lyric word beat, `karaoke-songs.js`).
    pub fn duration_secs(&self) -> f32 {
        let words: usize = self
            .lyrics_vi
            .iter()
            .map(|line| line.split_whitespace().count())
            .sum();
        (4.0 + words as f32) * self.beat_secs.max(0.2)
    }
}

/// Perimeter `ringWay` around the billiards table so players never cut through the pool felt (`billiards.js`).
pub fn billiards_ring_way(from: Vec3, to: Vec3, table_x: f32, table_z: f32) -> Vec<Vec3> {
    let corners = [
        Vec3::new(table_x - 1.35, 0.0, table_z - 1.05),
        Vec3::new(table_x + 1.35, 0.0, table_z - 1.05),
        Vec3::new(table_x + 1.35, 0.0, table_z + 1.05),
        Vec3::new(table_x - 1.35, 0.0, table_z + 1.05),
    ];
    let nearest = |p: Vec3| -> usize {
        corners
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
            .map(|(i, _)| i)
            .unwrap_or(0)
    };
    let s = nearest(from);
    let e = nearest(to);
    if s == e {
        return vec![to];
    }
    let cw = (e + 4 - s) % 4;
    let ccw = (s + 4 - e) % 4;
    let mut path = Vec::with_capacity(5);
    let mut cur = s;
    path.push(corners[cur]);
    if cw <= ccw {
        for _ in 0..cw {
            cur = (cur + 1) % 4;
            path.push(corners[cur]);
        }
    } else {
        for _ in 0..ccw {
            cur = (cur + 3) % 4;
            path.push(corners[cur]);
        }
    }
    path.push(to);
    path
}

/// Deterministic Vietnamese karaoke machine score (`karaoke.js:111`: 78..=100, weighted to 90s).
pub fn karaoke_score(seed: u32) -> u8 {
    let h = seed.wrapping_mul(2_654_435_761) ^ (seed >> 13);
    let u = (h % 10_000) as f32 / 10_000.0;
    (78.0 + u.sqrt() * 22.0).round().clamp(78.0, 100.0) as u8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BilliardsStage {
    #[default]
    Idle,
    Gather,
    Playing,
    Over,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KaraokeStage {
    #[default]
    Idle,
    WalkIn,
    Singing,
    Scored,
}

#[derive(Resource, Debug, Clone)]
pub struct OfficeGamesState {
    pub billiards_stage: BilliardsStage,
    pub billiards_score: [u8; 2],
    pub billiards_shots: u32,
    pub billiards_turn: u8,
    pub billiards_shot_timer: f32,
    pub billiards_next_sim: f32,
    pub foosball_active: bool,
    pub foosball_score: [u8; 2],
    pub foosball_rally_ticks: u32,
    pub foosball_goal_timer: f32,
    pub foosball_next_sim: f32,
    pub gaming_active: bool,
    pub gaming_title_index: usize,
    pub gaming_score: [u8; 2],
    pub gaming_timer: f32,
    pub gaming_next_sim: f32,
    pub karaoke_stage: KaraokeStage,
    pub karaoke_song_index: usize,
    pub karaoke_last_score: Option<u8>,
    pub karaoke_songs_sung: u32,
    pub karaoke_elapsed: f32,
    pub karaoke_day: Option<u32>,
    pub karaoke_next_sim: f32,
}

impl Default for OfficeGamesState {
    fn default() -> Self {
        Self {
            billiards_stage: BilliardsStage::Idle,
            billiards_score: [0, 0],
            billiards_shots: 0,
            billiards_turn: 0,
            billiards_shot_timer: 0.0,
            billiards_next_sim: 180.0,
            foosball_active: false,
            foosball_score: [0, 0],
            foosball_rally_ticks: 0,
            foosball_goal_timer: 0.0,
            foosball_next_sim: 120.0,
            gaming_active: false,
            gaming_title_index: 0,
            gaming_score: [0, 0],
            gaming_timer: 0.0,
            gaming_next_sim: 150.0,
            karaoke_stage: KaraokeStage::Idle,
            karaoke_song_index: 0,
            karaoke_last_score: None,
            karaoke_songs_sung: 0,
            karaoke_elapsed: 0.0,
            karaoke_day: None,
            karaoke_next_sim: 240.0,
        }
    }
}

const BIL_X: f32 = 12.85;
const BIL_Z: f32 = 6.20;
const BIL_SPOTS: [[f32; 2]; 2] = [[12.35, 4.92], [11.78, 6.20]];
const FOOS_SPOTS: [(Vec3, f32); 2] = [
    (Vec3::new(10.35, 0.0, 6.28), 0.0),
    (Vec3::new(10.35, 0.0, 7.42), PI),
];
const SOFA_SPOTS: [Vec3; 2] = [Vec3::new(10.5, 0.0, 3.8), Vec3::new(11.5, 0.0, 3.8)];
const KTV_SPOTS: [Vec3; 2] = [Vec3::new(-0.75, 0.0, 7.4), Vec3::new(-0.75, 0.0, 7.12)];
const BIL_TARGET: u8 = 5;
const FOOS_TARGET: u8 = 5;

fn send_home(
    nav: &NavGraph,
    live: &LiveSessionWorker,
    chibi: &ChibiWorker,
    walker: &mut NavWalker,
    lifecycle: Option<Mut<'_, WorkerLifecycle>>,
    routine: &mut ActiveRoutine,
    recalled: bool,
) {
    routine.returning = true;
    routine.desired_prop = None;
    let arrive_anim = return_arrive_anim(live, recalled);
    sync_home_lifecycle(lifecycle, arrive_anim);
    walker.set_destination(
        nav,
        chibi.base_pos,
        routine.home_pos,
        routine.home_yaw,
        routine.home_sit,
        arrive_anim,
    );
}

/// Steps Billiards, Foosball, Sofa Console Gaming, and Karaoke Booth routines over `NavGraph`
/// with lazy `set_active_prop` and zero per-frame heap allocations.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_office_games_system(
    time: Res<Time>,
    mut commands: Commands,
    nav: Option<Res<NavGraph>>,
    clock: Option<Res<CastClock>>,
    mut events: Option<ResMut<CastEvents>>,
    mut coord: Option<ResMut<RoutineCoordinator>>,
    mut state: Option<ResMut<OfficeGamesState>>,
    chibi_cache: Option<Res<ChibiMeshCache>>,
    mut palette: Option<ResMut<WorldPalette>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut prop_ev: EventReader<PropActivated>,
    mut sfx: Option<ResMut<crate::audio::SfxEngine>>,
    mut workers_q: Query<
        (
            Entity,
            &LiveSessionWorker,
            &mut ChibiWorker,
            &mut NavWalker,
            Option<&mut WorkerLifecycle>,
            Option<&mut ActiveRoutine>,
            Option<&ActivePropEntity>,
        ),
        (Without<crate::cast::OfficeStaffNpc>, Without<SubagentWorker>),
    >,
    mut bil_tbl_q: Query<&mut BilliardsTable>,
    mut bil_balls_q: Query<&mut BilliardsBall>,
    mut ktv_q: Query<&mut KaraokeBooth>,
) {
    let (
        Some(nav),
        Some(clock),
        Some(events),
        Some(coord),
        Some(state),
        Some(cache),
        Some(pal),
        Some(mats),
    ) = (
        nav.as_deref(),
        clock.as_deref(),
        events.as_deref_mut(),
        coord.as_deref_mut(),
        state.as_deref_mut(),
        chibi_cache.as_deref(),
        palette.as_deref_mut(),
        materials.as_deref_mut(),
    )
    else {
        return;
    };

    // Pro/HQ-only leisure props: if switched to Cozy, reset active state and release any lingering
    // game routines cleanly back to valid Cozy desks with stowed props.
    if !nav.layout().is_pro() {
        for _ in prop_ev.read() {}
        state.billiards_stage = BilliardsStage::Idle;
        state.foosball_active = false;
        state.gaming_active = false;
        state.karaoke_stage = KaraokeStage::Idle;
        state.karaoke_elapsed = 0.0;
        for (ent, live, chibi, mut walker, lifecycle, routine_opt, active_prop) in &mut workers_q {
            let Some(routine) = routine_opt else {
                continue;
            };
            if matches!(
                routine.kind,
                RoutineKind::Billiards
                    | RoutineKind::Foosball
                    | RoutineKind::Gaming
                    | RoutineKind::Karaoke
            ) {
                let arrive_anim = return_arrive_anim(live, is_worker_recalled(live));
                sync_home_lifecycle(lifecycle, arrive_anim);
                if let Some(ds) = nav.desk_spot(live.desk_index) {
                    walker.set_destination(nav, chibi.base_pos, ds.pos, ds.face, ds.sit, arrive_anim);
                }
                sync_lazy_prop(&mut commands, cache, pal, mats, ent, active_prop, None);
                commands.entity(ent).remove::<ActiveRoutine>();
            }
        }
        return;
    }

    let mut prop_billiards = false;
    let mut prop_gaming = false;
    let mut prop_karaoke = false;
    for ev in prop_ev.read() {
        match ev.id {
            "billiards" => prop_billiards = true,
            "game-tv" | "game_tv" => prop_gaming = true,
            "karaoke" => prop_karaoke = true,
            _ => {}
        }
    }

    let dt = time.delta_secs().clamp(0.0, 0.1);
    let m = clock.minutes;

    // Pass 1: Step existing office-game participants & collect per-game readiness on stack.
    let mut bil_total = 0u8;
    let mut bil_returning = 0u8;
    let mut bil_arrived = 0u8;
    let mut bil_recalled = false;
    let mut bil_done = false;

    let mut foos_total = 0u8;
    let mut foos_arrived = 0u8;
    let mut foos_recalled = false;
    let mut foos_done = false;

    let mut game_total = 0u8;
    let mut game_arrived = 0u8;
    let mut game_recalled = false;
    let mut game_done = false;

    let mut ktv_total = 0u8;
    let mut ktv_arrived = 0u8;
    let mut ktv_walking = false;
    let mut ktv_returning_walking = false;
    let mut ktv_recalled = false;
    let mut ktv_done = false;

    for (ent, live, mut chibi, walker, _lifecycle, routine_opt, active_prop) in &mut workers_q {
        let Some(mut routine) = routine_opt else {
            continue;
        };
        if !matches!(
            routine.kind,
            RoutineKind::Billiards
                | RoutineKind::Foosball
                | RoutineKind::Gaming
                | RoutineKind::Karaoke
        ) {
            continue;
        }

        if routine.returning {
            sync_lazy_prop(&mut commands, cache, pal, mats, ent, active_prop, None);
            if walker.is_walking() {
                if routine.kind == RoutineKind::Billiards {
                    bil_returning += 1;
                } else if routine.kind == RoutineKind::Karaoke {
                    ktv_returning_walking = true;
                }
            } else {
                commands.entity(ent).remove::<ActiveRoutine>();
            }
            continue;
        }

        // Dwell ONLY counts down after arrival (!walker.is_walking()).
        if !walker.is_walking() && routine.dwell_secs > 0.0 {
            routine.dwell_secs = (routine.dwell_secs - dt).max(0.0);
        }

        let recalled = is_worker_recalled(live);
        match routine.kind {
            RoutineKind::Billiards => {
                bil_total += 1;
                if recalled {
                    bil_recalled = true;
                }
                if !walker.is_walking() {
                    bil_arrived += 1;
                    if routine.dwell_secs <= 0.0 {
                        bil_done = true;
                    }
                }
            }
            RoutineKind::Foosball => {
                foos_total += 1;
                if recalled {
                    foos_recalled = true;
                }
                if !walker.is_walking() {
                    foos_arrived += 1;
                    if routine.dwell_secs <= 0.0 {
                        foos_done = true;
                    }
                }
            }
            RoutineKind::Gaming => {
                game_total += 1;
                if recalled {
                    game_recalled = true;
                }
                if !walker.is_walking() {
                    game_arrived += 1;
                    if routine.dwell_secs <= 0.0 {
                        game_done = true;
                    }
                }
            }
            RoutineKind::Karaoke => {
                ktv_total += 1;
                if recalled {
                    ktv_recalled = true;
                }
                if walker.is_walking() {
                    ktv_walking = true;
                } else {
                    ktv_arrived += 1;
                    if state.karaoke_stage == KaraokeStage::Singing {
                        chibi.anim = WorkerAnim::Sing;
                    }
                    if routine.dwell_secs <= 0.0 && state.karaoke_stage == KaraokeStage::Scored {
                        ktv_done = true;
                    }
                }
            }
            _ => {}
        }

        sync_lazy_prop(
            &mut commands,
            cache,
            pal,
            mats,
            ent,
            active_prop,
            routine.desired_prop,
        );
    }

    // Advance Billiards match state (keep `Over` alive while players walk back to desks)
    let mut end_bil = false;
    if bil_total == 0 {
        if bil_returning == 0 {
            state.billiards_stage = BilliardsStage::Idle;
        }
    } else if bil_recalled || bil_done || bil_total < 2 {
        end_bil = true;
        state.billiards_stage = BilliardsStage::Over;
    } else if state.billiards_stage == BilliardsStage::Gather && bil_arrived == 2 {
        state.billiards_stage = BilliardsStage::Playing;
        state.billiards_shot_timer = 0.0;
    } else if state.billiards_stage == BilliardsStage::Playing && bil_arrived == 2 {
        state.billiards_shot_timer -= dt;
        if state.billiards_shot_timer <= 0.0 {
            state.billiards_shot_timer = 1.6;
            state.billiards_shots += 1;
            let turn = (state.billiards_turn & 1) as usize;
            if state.billiards_shots % 2 == 1 {
                state.billiards_score[turn] = state.billiards_score[turn].saturating_add(1);
            } else {
                state.billiards_turn = 1 - state.billiards_turn;
            }
            // Trigger live cue-ball physics break on the 3D BilliardsTable
            if let Ok(mut tbl) = bil_tbl_q.single_mut() {
                tbl.active = true;
            }
            for mut ball in &mut bil_balls_q {
                if ball.number == 0 {
                    let sign = if state.billiards_turn == 0 { 1.0 } else { -1.0 };
                    ball.vel = Vec2::new(0.12 * sign, -2.3);
                    break;
                }
            }
            if state.billiards_score[0] >= BIL_TARGET || state.billiards_score[1] >= BIL_TARGET {
                end_bil = true;
                state.billiards_stage = BilliardsStage::Over;
            }
        }
    }

    // Advance Foosball rally state
    let mut end_foos = false;
    if foos_total == 0 {
        state.foosball_active = false;
    } else if foos_recalled || foos_done || foos_total < 2 {
        end_foos = true;
        state.foosball_active = false;
    } else if foos_arrived == 2 {
        state.foosball_rally_ticks += 1;
        state.foosball_goal_timer += dt;
        if state.foosball_goal_timer >= 2.2 {
            state.foosball_goal_timer = 0.0;
            let side = (state.foosball_rally_ticks as usize) & 1;
            state.foosball_score[side] = state.foosball_score[side].saturating_add(1);
            if state.foosball_score[0] >= FOOS_TARGET || state.foosball_score[1] >= FOOS_TARGET {
                end_foos = true;
                state.foosball_active = false;
            }
        }
    }

    // Advance Sofa Gaming state
    let mut end_game = false;
    if game_total == 0 {
        state.gaming_active = false;
    } else if game_recalled || game_done {
        end_game = true;
        state.gaming_active = false;
    } else if game_arrived == game_total {
        state.gaming_timer += dt;
        if state.gaming_timer >= 2.5 {
            state.gaming_timer = 0.0;
            let side = (state.gaming_score[0] as usize + state.gaming_score[1] as usize) & 1;
            state.gaming_score[side] = state.gaming_score[side].saturating_add(1);
        }
    }

    // Advance Karaoke Booth state + glass door (only touch door when singers are active/moving)
    let mut end_ktv = false;
    if ktv_total == 0 {
        state.karaoke_stage = KaraokeStage::Idle;
    } else if ktv_recalled || ktv_done {
        end_ktv = true;
        state.karaoke_stage = KaraokeStage::Idle;
    } else if state.karaoke_stage == KaraokeStage::WalkIn && ktv_arrived == ktv_total {
        state.karaoke_stage = KaraokeStage::Singing;
        state.karaoke_elapsed = 0.0;
    } else if state.karaoke_stage == KaraokeStage::Singing {
        let song = &KARAOKE_SONGS[state.karaoke_song_index % KARAOKE_SONGS.len()];
        if let Some(eng) = sfx.as_deref_mut() {
            eng.play_karaoke_phrase(song, state.karaoke_elapsed, false);
        }
        state.karaoke_elapsed += dt;
        let full_dur = song.duration_secs();
        if state.karaoke_elapsed >= full_dur {
            let seed = clock
                .day_index
                .wrapping_mul(97)
                .wrapping_add(state.karaoke_songs_sung.wrapping_mul(31))
                .wrapping_add(state.karaoke_song_index as u32 + 7);
            state.karaoke_last_score = Some(karaoke_score(seed));
            state.karaoke_songs_sung += 1;
            state.karaoke_stage = KaraokeStage::Scored;
            state.karaoke_elapsed = 0.0;
            if let Some(eng) = sfx.as_deref_mut() {
                eng.play_sfx(crate::audio::SfxKind::Clap);
            }
        }
    } else if state.karaoke_stage == KaraokeStage::Scored {
        state.karaoke_elapsed += dt;
        if state.karaoke_elapsed >= 2.0 {
            end_ktv = true;
            state.karaoke_stage = KaraokeStage::Idle;
        }
    }
    if ktv_total > 0 || ktv_returning_walking || end_ktv {
        let want_open = ktv_walking || ktv_returning_walking || end_ktv;
        for mut booth in &mut ktv_q {
            booth.target_open = if want_open { 1.15 } else { 0.0 };
        }
    }

    // Pass 2: Send finished / recalled participants back to their desks.
    if end_bil || end_foos || end_game || end_ktv {
        for (ent, live, chibi, mut walker, lifecycle, routine_opt, active_prop) in &mut workers_q {
            let Some(mut routine) = routine_opt else {
                continue;
            };
            if routine.returning {
                continue;
            }
            let should_end = match routine.kind {
                RoutineKind::Billiards => end_bil,
                RoutineKind::Foosball => end_foos,
                RoutineKind::Gaming => end_game,
                RoutineKind::Karaoke => end_ktv,
                _ => false,
            };
            if should_end {
                send_home(
                    nav,
                    live,
                    &chibi,
                    &mut walker,
                    lifecycle,
                    &mut routine,
                    is_worker_recalled(live),
                );
                sync_lazy_prop(&mut commands, cache, pal, mats, ent, active_prop, None);
            }
        }
    }

    // Pass 3: Collect free resting workers into a fixed stack buffer (zero heap allocations).
    let mut free_buf: [Option<(Entity, Vec3, f32, bool)>; 16] = [None; 16];
    let mut free_len = 0usize;
    for (ent, live, chibi, walker, _, routine_opt, _) in &workers_q {
        if free_len >= free_buf.len() {
            break;
        }
        if routine_opt.is_none()
            && is_worker_resting(live)
            && !walker.is_walking()
            && !coord.is_claimed(ent)
        {
            let (hx, hy, hs) = nav
                .desk_spot(live.desk_index)
                .map(|d| (d.pos, d.face, d.sit))
                .unwrap_or((chibi.base_pos, chibi.base_yaw, chibi.sitting));
            free_buf[free_len] = Some((ent, hx, hy, hs));
            free_len += 1;
        }
    }
    let mut next_free = 0usize;

    // 1. Start Billiards (10:00–22:00 auto with cooldown, prop click, or force)
    let auto_bil = (600..1320).contains(&m) && clock.sim_secs >= state.billiards_next_sim;
    let want_bil = events.force_billiards || prop_billiards || auto_bil;
    if state.billiards_stage == BilliardsStage::Idle
        && want_bil
        && free_len.saturating_sub(next_free) >= 2
    {
        events.force_billiards = false;
        state.billiards_stage = BilliardsStage::Gather;
        state.billiards_score = [0, 0];
        state.billiards_shots = 0;
        state.billiards_turn = 0;
        state.billiards_shot_timer = 0.0;
        state.billiards_next_sim = clock.sim_secs + 300.0;
        for slot in 0..2 {
            let Some((ent, home_pos, home_yaw, home_sit)) = free_buf[next_free] else {
                break;
            };
            next_free += 1;
            if !coord.claim(ent) {
                continue;
            }
            let [tx, tz] = BIL_SPOTS[slot];
            let target = Vec3::new(tx, 0.0, tz);
            let face = face_to(tx, tz, BIL_X, BIL_Z);
            if let Ok((_, _, chibi, mut walker, _, _, active_prop)) = workers_q.get_mut(ent) {
                walker.set_destination(nav, chibi.base_pos, target, face, false, WorkerAnim::Rest);
                commands.entity(ent).insert(ActiveRoutine::new(
                    RoutineKind::Billiards,
                    slot as u8,
                    30.0,
                    home_pos,
                    home_yaw,
                    home_sit,
                    Some(PropKind::Cue),
                ));
                sync_lazy_prop(
                    &mut commands,
                    cache,
                    pal,
                    mats,
                    ent,
                    active_prop,
                    Some(PropKind::Cue),
                );
            }
        }
    }

    // 2. Start Foosball (09:00–21:00 auto with cooldown, or force)
    let auto_foos = (540..1260).contains(&m) && clock.sim_secs >= state.foosball_next_sim;
    let want_foos = events.force_foosball || auto_foos;
    if !state.foosball_active && want_foos && free_len.saturating_sub(next_free) >= 2 {
        events.force_foosball = false;
        state.foosball_active = true;
        state.foosball_score = [0, 0];
        state.foosball_rally_ticks = 0;
        state.foosball_goal_timer = 0.0;
        state.foosball_next_sim = clock.sim_secs + 240.0;
        for slot in 0..2 {
            let Some((ent, home_pos, home_yaw, home_sit)) = free_buf[next_free] else {
                break;
            };
            next_free += 1;
            if !coord.claim(ent) {
                continue;
            }
            let (target, face) = FOOS_SPOTS[slot];
            if let Ok((_, _, chibi, mut walker, _, _, _)) = workers_q.get_mut(ent) {
                walker.set_destination(nav, chibi.base_pos, target, face, false, WorkerAnim::Work);
                commands.entity(ent).insert(ActiveRoutine::new(
                    RoutineKind::Foosball,
                    slot as u8,
                    25.0,
                    home_pos,
                    home_yaw,
                    home_sit,
                    None,
                ));
            }
        }
    }

    // 3. Start Sofa Console Gaming (09:00–22:00 auto with cooldown, prop click, or force)
    let auto_game = (540..1320).contains(&m) && clock.sim_secs >= state.gaming_next_sim;
    let want_game = events.force_gaming || prop_gaming || auto_game;
    if !state.gaming_active && want_game && free_len.saturating_sub(next_free) >= 1 {
        events.force_gaming = false;
        state.gaming_active = true;
        state.gaming_score = [0, 0];
        state.gaming_timer = 0.0;
        state.gaming_next_sim = clock.sim_secs + 300.0;
        state.gaming_title_index = (state.gaming_title_index + 1) % 3;
        let seats = free_len.saturating_sub(next_free).min(2);
        for slot in 0..seats {
            let Some((ent, home_pos, home_yaw, home_sit)) = free_buf[next_free] else {
                break;
            };
            next_free += 1;
            if !coord.claim(ent) {
                continue;
            }
            let target = SOFA_SPOTS[slot];
            if let Ok((_, _, chibi, mut walker, _, _, active_prop)) = workers_q.get_mut(ent) {
                walker.set_destination(nav, chibi.base_pos, target, PI, true, WorkerAnim::Rest);
                commands.entity(ent).insert(ActiveRoutine::new(
                    RoutineKind::Gaming,
                    slot as u8,
                    24.0,
                    home_pos,
                    home_yaw,
                    home_sit,
                    Some(PropKind::Gamepad),
                ));
                sync_lazy_prop(
                    &mut commands,
                    cache,
                    pal,
                    mats,
                    ent,
                    active_prop,
                    Some(PropKind::Gamepad),
                );
            }
        }
    }

    // 4. Start Karaoke Booth (Friday afternoon per-day guard, 11:00–22:00 cooldown, prop click, or force)
    let friday_karaoke = clock.is_friday()
        && clock.is_workday
        && (16 * 60 + 30..21 * 60).contains(&m)
        && state.karaoke_day != Some(clock.day_index);
    let auto_ktv = (660..1320).contains(&m) && clock.sim_secs >= state.karaoke_next_sim;
    let want_ktv = events.force_karaoke || prop_karaoke || friday_karaoke || auto_ktv;
    if state.karaoke_stage == KaraokeStage::Idle
        && want_ktv
        && free_len.saturating_sub(next_free) >= 1
    {
        events.force_karaoke = false;
        if friday_karaoke {
            state.karaoke_day = Some(clock.day_index);
        }
        state.karaoke_stage = KaraokeStage::WalkIn;
        state.karaoke_elapsed = 0.0;
        state.karaoke_next_sim = clock.sim_secs + 360.0;
        state.karaoke_song_index = if clock.is_friday() {
            2 // "Chiều thứ Sáu"
        } else if clock.is_monday() {
            1 // "Thứ Hai đầu tuần"
        } else {
            (state.karaoke_songs_sung as usize) % KARAOKE_SONGS.len()
        };
        let singers = free_len.saturating_sub(next_free).min(2);
        for slot in 0..singers {
            let Some((ent, home_pos, home_yaw, home_sit)) = free_buf[next_free] else {
                break;
            };
            next_free += 1;
            if !coord.claim(ent) {
                continue;
            }
            let target = KTV_SPOTS[slot];
            if let Ok((_, _, chibi, mut walker, _, _, active_prop)) = workers_q.get_mut(ent) {
                walker.set_destination(
                    nav,
                    chibi.base_pos,
                    target,
                    -FRAC_PI_2,
                    false,
                    WorkerAnim::Sing,
                );
                let song_dwell =
                    KARAOKE_SONGS[state.karaoke_song_index % KARAOKE_SONGS.len()].duration_secs()
                        + 5.0;
                commands.entity(ent).insert(ActiveRoutine::new(
                    RoutineKind::Karaoke,
                    slot as u8,
                    song_dwell,
                    home_pos,
                    home_yaw,
                    home_sit,
                    Some(PropKind::Mic),
                ));
                sync_lazy_prop(
                    &mut commands,
                    cache,
                    pal,
                    mats,
                    ent,
                    active_prop,
                    Some(PropKind::Mic),
                );
            }
        }
    }
}

/// Animates the 8 chrome foosball rods (lateral slide toward ball + kick spin impulse) and
/// sub-stepped white `FoosballBall` pitch ricochets when an office match is active or clicked.
pub fn animate_foosball_system(
    time: Res<Time>,
    state: Option<Res<OfficeGamesState>>,
    mut prop_ev: EventReader<PropActivated>,
    mut click_burst: Local<f32>,
    mut rods_q: Query<
        (&mut crate::pro_floor::FoosballRod, &mut Transform),
        Without<crate::pro_floor::FoosballBall>,
    >,
    mut ball_q: Query<
        (&mut crate::pro_floor::FoosballBall, &mut Transform),
        Without<crate::pro_floor::FoosballRod>,
    >,
) {
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let t = time.elapsed_secs();
    for ev in prop_ev.read() {
        if ev.id == "foosball" {
            *click_burst = 3.0;
        }
    }
    if *click_burst > 0.0 {
        *click_burst = (*click_burst - dt).max(0.0);
    }
    let active = state.as_deref().is_some_and(|s| s.foosball_active) || *click_burst > 0.0;
    if !active || dt <= 0.0 {
        return;
    }

    let Ok((mut ball, mut ball_tf)) = ball_q.single_mut() else {
        return;
    };
    const XMAX: f32 = 0.53;
    const ZMAX: f32 = 0.28;
    const ROD_XS: [f32; 8] = [-0.47, -0.33, -0.19, -0.06, 0.06, 0.19, 0.33, 0.47];
    const MEN: [usize; 8] = [1, 2, 3, 5, 5, 3, 2, 1];
    let man_z = |n: usize, k: usize| -> f32 {
        if n <= 1 {
            0.0
        } else {
            (k as f32 - (n as f32 - 1.0) * 0.5) * (0.5 / (n as f32 - 1.0))
        }
    };

    let prev_x = ball.rel_pos.x;
    let step = ball.vel * dt;
    ball.rel_pos += step;
    ball.vel *= (1.0 - 0.15 * dt).clamp(0.8, 1.0);
    if ball.rel_pos.y.abs() > ZMAX {
        ball.rel_pos.y = ball.rel_pos.y.signum() * ZMAX;
        ball.vel.y = -ball.vel.y;
    }
    if ball.rel_pos.x.abs() > XMAX {
        if ball.rel_pos.y.abs() < 0.10 {
            ball.rel_pos = Vec2::new(0.0, (t * 3.1).sin() * 0.10);
            ball.vel = Vec2::new(if prev_x < 0.0 { 0.45 } else { -0.45 }, 0.28 * (t * 5.0).cos());
        } else {
            ball.rel_pos.x = ball.rel_pos.x.signum() * XMAX;
            ball.vel.x = -ball.vel.x;
        }
    }
    if ball.vel.x.abs() < 0.12 {
        ball.vel.x = if ball.vel.x < 0.0 { -0.32 } else { 0.32 };
    }
    ball_tf.translation =
        ball.table_center + Vec3::new(ball.rel_pos.x, 0.0, ball.rel_pos.y);

    for (mut rod, mut rtf) in &mut rods_q {
        let rx = ROD_XS[rod.rod_index as usize % 8];
        let n = MEN[rod.rod_index as usize % 8];
        let mut best_dz = 9.0_f32;
        for k in 0..n {
            let dz = ball.rel_pos.y - man_z(n, k);
            if dz.abs() < best_dz.abs() {
                best_dz = dz;
            }
        }
        let target_slide = best_dz.clamp(-0.07, 0.07);
        rod.slide_z += (target_slide - rod.slide_z) * (dt * 6.0).min(1.0);
        if (prev_x - rx) * (ball.rel_pos.x - rx) <= 0.0 && (best_dz - rod.slide_z).abs() < 0.05 {
            let dir = if rod.team == 0 { 1.0 } else { -1.0 };
            ball.vel.x = dir * 0.95;
            ball.vel.y = (ball.vel.y + (t * 7.0 + rod.rod_index as f32).sin() * 0.35).clamp(-0.6, 0.6);
            ball.rel_pos.x = rx + dir * 0.025;
            rod.spin_vel = dir * 18.0;
        }
        rod.spin_vel *= (-dt * 5.0).exp();
        rod.kick_angle += rod.spin_vel * dt;
        if rod.spin_vel.abs() < 1.0 {
            let fidget = (t * 3.0 + rod.rod_index as f32).sin() * 0.25;
            rod.kick_angle += (fidget - rod.kick_angle) * (dt * 3.0).min(1.0);
        }
        rtf.translation.z = rod.base_z + rod.slide_z;
        rtf.rotation = Quat::from_rotation_z(rod.kick_angle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrops::BackdropKind;
    use crate::cast::{RoutineKind, begin_cast_tick_system};
    use crate::chibi::{ChibiLook, WorkerAnim};
    use crate::chibi_props::PropKind;
    use crate::layout::OfficeLayout;
    use crate::palette::WorldEntity;
    use crate::people::{LiveWorkerSpec, step_nav_walkers_system, sync_live_workers_in_world};
    use crate::{
        BackdropAssets, OfficeIbl, SharedFontEngine, spawn_full_office_world,
        unload_full_office_world,
    };
    use std::path::PathBuf;
    use std::time::Duration;

    fn build_pro_world_with_resting_workers(count: usize) -> World {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        world.insert_resource(SharedFontEngine::new(assets_dir.clone()));
        world.insert_resource(Time::<()>::default());
        world.insert_resource(CastClock::default());
        world.insert_resource(CastEvents::default());
        world.insert_resource(RoutineCoordinator::default());
        world.insert_resource(OfficeGamesState::default());
        world.init_resource::<Events<PropActivated>>();

        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut imgs: Mut<Assets<Image>>| {
                    world.resource_scope(|world, mut shared_fonts: Mut<SharedFontEngine>| {
                        let fonts = shared_fonts.get_or_init();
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
        world.flush();

        let specs: Vec<LiveWorkerSpec> = (0..count)
            .map(|i| LiveWorkerSpec {
                session_id: format!("rest-worker-{i}"),
                agent: if i % 2 == 0 { "claude" } else { "codex" }.to_owned(),
                name: format!("Dev {i}"),
                status: "rest".to_owned(),
                desk_hint: i,
                tool_kind: None,
                tool_label: None,
                git_dirty: 0,
                subagents: Vec::new(),
            })
            .collect();
        sync_live_workers_in_world(&mut world, &specs, ChibiLook::Pixar);

        let nav = world.resource::<NavGraph>().clone();
        for (live, mut chibi, mut walker) in world
            .query::<(&LiveSessionWorker, &mut ChibiWorker, &mut NavWalker)>()
            .iter_mut(&mut world)
        {
            if let Some(ds) = nav.desk_spot(live.desk_index) {
                chibi.base_pos = ds.pos;
                chibi.base_yaw = ds.face;
                chibi.sitting = true;
                chibi.anim = WorkerAnim::Sleep;
                walker.waypoints.clear();
                walker.cursor = 0;
            }
        }
        world
    }

    fn tick(world: &mut World, sched: &mut Schedule, steps: usize, dt_ms: u64) {
        for _ in 0..steps {
            world
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(dt_ms));
            sched.run(world);
            world.flush();
        }
    }

    #[test]
    fn billiards_match_walks_two_workers_with_cues_and_triggers_shots() {
        let mut world = build_pro_world_with_resting_workers(4);
        let mut sched = Schedule::default();
        sched.add_systems(
            (
                begin_cast_tick_system,
                step_office_games_system,
                step_nav_walkers_system,
            )
                .chain(),
        );

        world.resource_mut::<CastClock>().minutes = 14 * 60;
        world.resource_mut::<CastEvents>().force_billiards = true;
        tick(&mut world, &mut sched, 1, 50);

        let players: Vec<(Entity, ActiveRoutine, Option<PropKind>)> = world
            .query::<(Entity, &ActiveRoutine, Option<&ActivePropEntity>)>()
            .iter(&world)
            .filter(|(_, r, _)| r.kind == RoutineKind::Billiards)
            .map(|(e, r, p)| (e, *r, p.map(|x| x.kind)))
            .collect();
        assert_eq!(players.len(), 2, "Billiards must claim exactly 2 resting workers");
        assert!(
            players.iter().all(|(_, _, p)| *p == Some(PropKind::Cue)),
            "Both billiards players must hold lazy PropKind::Cue"
        );

        // Advance until they arrive and take at least one shot.
        tick(&mut world, &mut sched, 260, 100);
        let st = world.resource::<OfficeGamesState>();
        assert!(
            st.billiards_shots >= 1,
            "Billiards match must trigger pool shots after players arrive; shots={}",
            st.billiards_shots
        );
    }

    #[test]
    fn foosball_and_gaming_and_karaoke_run_cleanly_without_mutual_conflict_and_zero_leaks() {
        let mut world = build_pro_world_with_resting_workers(8);
        let mut sched = Schedule::default();
        sched.add_systems(
            (
                begin_cast_tick_system,
                step_office_games_system,
                step_nav_walkers_system,
            )
                .chain(),
        );

        {
            let mut ev = world.resource_mut::<CastEvents>();
            ev.force_billiards = true;
            ev.force_foosball = true;
            ev.force_gaming = true;
            ev.force_karaoke = true;
        }
        tick(&mut world, &mut sched, 1, 50);

        // Verify all 4 games started on disjoint workers (zero double-booking).
        let mut bil = 0;
        let mut foos = 0;
        let mut game = 0;
        let mut ktv = 0;
        for (r, prop) in world
            .query::<(&ActiveRoutine, Option<&ActivePropEntity>)>()
            .iter(&world)
        {
            match r.kind {
                RoutineKind::Billiards => {
                    assert_eq!(prop.map(|p| p.kind), Some(PropKind::Cue));
                    bil += 1;
                }
                RoutineKind::Foosball => foos += 1,
                RoutineKind::Gaming => {
                    assert_eq!(prop.map(|p| p.kind), Some(PropKind::Gamepad));
                    game += 1;
                }
                RoutineKind::Karaoke => {
                    assert_eq!(prop.map(|p| p.kind), Some(PropKind::Mic));
                    ktv += 1;
                }
                _ => {}
            }
        }
        assert_eq!(bil, 2, "Billiards should claim 2 workers");
        assert_eq!(foos, 2, "Foosball should claim 2 workers");
        assert!(game >= 1, "Gaming should claim at least 1 worker");
        assert!(ktv >= 1, "Karaoke should claim at least 1 worker");

        // Advance long enough for karaoke to sing full song & score (78..=100) and foosball rally to tick.
        tick(&mut world, &mut sched, 420, 100);
        let st = world.resource::<OfficeGamesState>();
        assert!(st.foosball_rally_ticks > 0, "Foosball must advance rally ticks");
        let score = st
            .karaoke_last_score
            .expect("Karaoke must produce a 0..=100 score");
        assert!(
            (78..=100).contains(&score),
            "Karaoke score must be in authentic 78..=100 range, got {score}"
        );
        assert_eq!(KARAOKE_SONGS.len(), 4);
        assert_eq!(KARAOKE_SONGS[0].title_vi, "Deploy lúc nửa đêm");

        // Unload full office world -> 0 leaked entities, meshes, materials, or images.
        let world_ents: Vec<Entity> = world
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
                        world_ents,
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

        assert_eq!(
            world
                .query_filtered::<Entity, With<WorldEntity>>()
                .iter(&world)
                .count(),
            0
        );
        assert_eq!(world.resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 0);
        assert_eq!(world.resource::<Assets<Image>>().len(), 0);
    }

    #[test]
    fn pro_to_cozy_layout_switch_resets_office_games_with_zero_trapped_routines() {
        let mut world = build_pro_world_with_resting_workers(4);
        let mut sched = Schedule::default();
        sched.add_systems(
            (
                begin_cast_tick_system,
                step_office_games_system,
                step_nav_walkers_system,
            )
                .chain(),
        );

        world.resource_mut::<CastEvents>().force_billiards = true;
        world.resource_mut::<CastEvents>().force_karaoke = true;
        tick(&mut world, &mut sched, 1, 50);
        assert_eq!(
            world.resource::<OfficeGamesState>().billiards_stage,
            BilliardsStage::Gather
        );
        assert!(world.query::<&ActiveRoutine>().iter(&world).count() >= 3);

        // Switch NavGraph to Cozy layout mid-routine -> must clear OfficeGamesState & trapped ActiveRoutines
        world.insert_resource(NavGraph::for_layout(OfficeLayout::Cozy));
        tick(&mut world, &mut sched, 1, 50);

        let st = world.resource::<OfficeGamesState>();
        assert_eq!(st.billiards_stage, BilliardsStage::Idle);
        assert!(!st.foosball_active);
        assert!(!st.gaming_active);
        assert_eq!(st.karaoke_stage, KaraokeStage::Idle);
        assert_eq!(
            world.query::<&ActiveRoutine>().iter(&world).count(),
            0,
            "Pro -> Cozy switch must remove all trapped office-game ActiveRoutine markers"
        );
        assert_eq!(
            world
                .query_filtered::<&ActivePropEntity, With<LiveSessionWorker>>()
                .iter(&world)
                .count(),
            0,
            "Pro -> Cozy switch must stow all game props"
        );
    }

    #[test]
    fn idle_karaoke_preserves_manual_door_toggle_and_prop_click_starts_games() {
        let mut world = build_pro_world_with_resting_workers(4);
        let mut sched = Schedule::default();
        sched.add_systems(
            (
                begin_cast_tick_system,
                step_office_games_system,
                step_nav_walkers_system,
            )
                .chain(),
        );

        // Manually open karaoke door while idle -> step_office_games_system must NOT slam it shut!
        for mut booth in world.query::<&mut KaraokeBooth>().iter_mut(&mut world) {
            booth.target_open = 1.15;
        }
        tick(&mut world, &mut sched, 3, 50);
        for booth in world.query::<&KaraokeBooth>().iter(&world) {
            assert!(
                (booth.target_open - 1.15).abs() < 1e-4,
                "Idle karaoke system must not overwrite manual door open state"
            );
        }

        // Sending PropActivated("billiards") starts a 2-player Billiards game
        world.resource_mut::<Events<PropActivated>>().send(PropActivated {
            id: "billiards",
            place: "lounge",
            label: "Pool Table",
        });
        tick(&mut world, &mut sched, 1, 50);
        assert_eq!(
            world.resource::<OfficeGamesState>().billiards_stage,
            BilliardsStage::Gather
        );
    }

    #[test]
    fn foosball_spawns_8_rods_22_players_and_ball_and_wall_switch_only_toggles_desks_zone() {
        let mut app = crate::tests::minimal_3d_test_app(OfficeLayout::Pro);
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&crate::pro_floor::FoosballRod>()
                .iter(app.world())
                .count(),
            8
        );
        assert_eq!(
            app.world_mut()
                .query::<&crate::pro_floor::FoosballFigurines>()
                .iter(app.world())
                .map(|f| f.count)
                .sum::<usize>(),
            22
        );
        assert_eq!(
            app.world_mut()
                .query::<&crate::pro_floor::FoosballBall>()
                .iter(app.world())
                .count(),
            1
        );

        app.world_mut().resource_mut::<crate::lights::LightingState>().night = true;
        app.update();
        app.world_mut()
            .resource_mut::<Events<PropActivated>>()
            .send(PropActivated {
                id: "switches",
                place: "office",
                label: "Light Switch",
            });
        app.world_mut()
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_millis(50));
        app.update();

        let occ = app
            .world()
            .resource::<crate::lights::RoomLampOccupancyState>();
        assert!(
            occ.manual_off[0],
            "Pro wall switch must toggle ROOM_LAMP_ZONES[0] ('desks') off"
        );
        assert!(
            occ.manual_off[1..].iter().all(|&off| !off),
            "Pro wall switch must NEVER turn off non-desk room lamp zones"
        );
    }

    #[test]
    fn karaoke_plays_full_song_duration_not_4s() {
        let song0 = &KARAOKE_SONGS[0];
        assert!(
            song0.duration_secs() >= 18.0,
            "full karaoke song duration must be >= 18s, got {}",
            song0.duration_secs()
        );

        let mut world = build_pro_world_with_resting_workers(2);
        let mut sched = Schedule::default();
        sched.add_systems(
            (
                begin_cast_tick_system,
                step_office_games_system,
                step_nav_walkers_system,
            )
                .chain(),
        );
        world.resource_mut::<CastEvents>().force_karaoke = true;
        tick(&mut world, &mut sched, 1, 50);

        // Advance until singer reaches Singing stage
        for _ in 0..150 {
            tick(&mut world, &mut sched, 1, 100);
            if world.resource::<OfficeGamesState>().karaoke_stage == KaraokeStage::Singing {
                break;
            }
        }
        assert_eq!(
            world.resource::<OfficeGamesState>().karaoke_stage,
            KaraokeStage::Singing
        );

        // Advance 5.0 seconds (> old 4.0s cutoff): MUST still be singing, NOT prematurely scored!
        tick(&mut world, &mut sched, 50, 100);
        let st_mid = world.resource::<OfficeGamesState>();
        assert_eq!(
            st_mid.karaoke_stage,
            KaraokeStage::Singing,
            "karaoke must still be singing at 5s (not cut off at 4s)"
        );
        assert!(st_mid.karaoke_last_score.is_none());

        // Advance remaining song duration -> must score cleanly in 78..=100
        tick(&mut world, &mut sched, 260, 100);
        let st_end = world.resource::<OfficeGamesState>();
        assert!(
            st_end.karaoke_last_score.is_some_and(|s| (78..=100).contains(&s)),
            "karaoke must finish full song and award score"
        );
    }
}
