# Plan 5: Cast, Real Outdoor Navigation, 15 Life Systems, Replay/Timelapse & 48 kHz Audio Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (STRICTLY SEQUENTIAL — NEVER concurrent `cargo` or GPU captures). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate NPC/demo leaks, wire real outdoor `SpotFinder` navigation + restroom/subagent routines + workday staff schedules, connect all 15 `life/` systems to live events & visuals, fix Replay midnight ranges / `snap` / `10x..120x` / `#rp-rec` MP4 recording, and calibrate the 48 kHz polyphonic Win32 `waveOut` audio engine (`12 ms` exponential attack, clean linear mix, fresh noise, `whistle()` & `clink()`).

**Architecture:** Unify navigation around actual spawned `SpotFinder` destination transforms (`nav.rs`), give every worker/NPC/subagent full spot reservation & workday lifecycle (`people.rs`, `cast/*`), connect all dormant `life_systems/*` hooks (`FireDrill` outdoor muster, `LiftService` flicker, `Nap` 16% dimming, `Quota` breaks/bell, `Weather` clouds/lightning, `Photostrips` 4-frame chibi strips, `Trophies` confetti/toast), align `replay.rs` + `mp4_mux.rs`, and tune `audio.rs` DSP to exact WebAudio math.

**Tech Stack:** Rust 2024, Bevy 0.16, Win32 `waveOutOpen` (`windows-sys`), Media Foundation `IMFSinkWriter`.

**Spec:** `docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md` (§1–§3)

## Global Constraints

- **Ultra-Low-RAM Rule:** `.cargo/config.toml` `jobs = 1`, `codegen-units = 4`. Run ONLY single-crate tests (`-j 1 -p station-3d --lib <filter> -- --test-threads=1`).
- **Golden Reference:** `khanh020905/my-office` (`src/office/{people,life,demo,replay,audio}/*`).
- **Ultra-Atomic Commits:** 1 concern per Conventional Commit (`<= 72 chars`).

## Review Focus

1. **`"Huy"` & `"An"` Preview NPC Despawn Leak:** Tagging sofa gamer `"Huy"` and karaoke singer `"An"` with `PreviewCastWorker` MUST guarantee zero ghost NPCs remain clipping through live/demo workers when sessions sync (pinned in Task 1).
2. **Initial Snapshot Seated Workers vs Elevator Pileup:** When `sync_live_workers_and_screens` receives the initial session snapshot or boots Demo mode, existing sessions MUST spawn seated at desks (`walk_in = false`), walking in through the lift ONLY for newly arriving live sessions (pinned in Task 1).
3. **Fire Drill Outdoor Muster & `EvSwap` Wrong SFX:** Triggering Fire Drill MUST march all occupants to the outdoor `muster_point_world()` `"ĐIỂM TẬP KẾT"` sign (not lobby node `"I"`), and `RoutineKind::EvSwap` MUST play `SfxKind::Beep`/`Coin` (never copy-pasted `SfxKind::Mixue`) (pinned in Tasks 2 & 3).
4. **Replay Midnight Boundaries & Baseline `"snap"` Events:** `Today`/`Yesterday` ranges MUST snap to local `00:00` midnight (not rolling `24h`/`48h`), and `compute_snapshot_at` MUST apply `k == "snap"` records so pre-existing sessions appear at playback start (pinned in Task 4).
5. **Audio Envelope & Replay Mute:** `audio.rs` tone synthesis MUST use fixed `12 ms` exponential attack + exponential decay without `2x–7x` gain clipping, fresh PRNG noise per call, and automatic silence whenever `ReplayState.active == true` (pinned in Task 5).

---

## File Structure

- Modify: `crates/station-3d/src/people.rs`, `crates/station-3d/src/nav.rs`, `crates/station-3d/src/demo.rs` — tag `"Huy"`/`"An"` `PreviewCastWorker`, initial snapshot seated spawn, wire `StationKind::Wc`/`Sink` + `StationKind::Tests`, subagent parent-tinted shirt + meeting/report walk + lift exit, depth-test-free dashed `TeamLineDash`, real `SpotFinder` outdoor destination registry + signalized crosswalk waits, 2-task/project localized demo simulation + `demoMac`/`demoBurn`.
- Modify: `crates/station-3d/src/cast/{mod,staff_roles,meals_breaks,office_games,street_outings}.rs` — workday arrival/departure for Director/HR/Accountant/Receptionist, Receptionist altar ritual, Cleaner `18:30–19:30` holding `Mop` + trolley + wet signs, scheduled Shopee courier parcel + unboxing, live-tenure Intern/Farewell (replacing hardcoded desks 6/7), Guard booth/gate/night torch, `ComNha` rotating box + `Micro` SFX, `Teatime` bowls/tray, `Duty` plant watering/trash, `Billiards` perimeter `ringWay`, full-duration `Karaoke` (remove 4s cutoff & dead `people.rs` array), `Outings` Ministop/Long Châu/Mixue + `Nhau` Grab ride home + `Photobooth` props & whiteboard strip + `Pickleball` CI sync + `EvSwap` e-scooter & fixed SFX.
- Modify: `crates/station-3d/src/life_systems/{mod,altar,drill_lift,seasons_weather,workflow_life}.rs`, `crates/station-3d/src/life.rs`, `crates/station-app/src/bridge/sync.rs` — live `CastClock` in demo/offline, Hùng Kings + 2025/2027 `day-swaps`, Fire Drill outdoor muster + `22s` alarm + armbands + HR clipboard + Guard extinguisher + `Clap`, Lift Service live trigger + light flicker + tech toolbox/sticker, Midday Nap `16%` dim + desk doze/blanket + `13:30` wake, Quota break + desk bell, Postbox count plate + worker letters + lift postman, Open-Meteo `precipitation,cloud_cover` + sun attenuation + live `lightning_pulse_strength` flash + `3,600` rain lines, 4-frame chibi `Photostrips`, `Trophies` milestone confetti/toast.
- Modify: `crates/station-3d/src/replay.rs`, `crates/station-app/src/bridge/actions_office.rs`, `crates/station-app/src/bridge/capture_media.rs` — local midnight `Today`/`Yesterday`, `10x|30x|60x|120x` speeds + `REPLAY_MOTION = 2`, `"snap"` baseline restore, `fail`/`deploy` colored `sqrt` heatmap, `#rp-rec` replay-to-MP4 recording via `MfMp4Encoder`.
- Modify: `crates/station-3d/src/audio.rs` — `12 ms` exponential attack + exponential decay, exact WebAudio gains without `tanh()` distortion, per-play PRNG noise/claps, `SfxKind::Whistle` (CSGT pea-whistle) & `SfxKind::Clink` (*quán nhậu*), automatic mute during `Replay` and `reduce_motion` `'key'` mute.

---

### Task 1: Fix `"Huy"`/`"An"` Leak, Initial Seated Spawns, `Wc`/`Sink`/Subagents, Real `SpotFinder` Outdoor Nav & Demo Fidelity

**Files:**
- Modify: `crates/station-3d/src/people.rs:400-560, 585-945, 1105-1160`
- Modify: `crates/station-3d/src/nav.rs:85-100, 860-885, 1025-1220`
- Modify: `crates/station-3d/src/demo.rs`

**Interfaces:**
- Produces:
  - `PreviewCastWorker` inserted on `"Huy"` & `"An"` (`0` leaked NPCs on live/demo sync).
  - `sync_live_workers_and_screens`: initial snapshot / demo spawns seated (`WorkerLifecycle::Seated`); subsequent new sessions arrive via lift (`WorkerLifecycle::Arriving`).
  - `NavGraph::register_outdoor_spot(kind: OutdoorDest, world_pos: Vec3)` populated directly by `SpotFinder` (`shops_walkin`, `eat_com`, `scenes_a`, `scenes_b`) with pedestrian crosswalk signal checks.
  - Active `StationKind::Wc`, `StationKind::Sink`, `StationKind::Tests` routines; subagent parent-tinted shirt + meeting/report delivery + lift exit; depth-test-free `TeamLineDash`.

- [ ] **Step 1: Write failing tests in `people.rs` and `nav.rs`**
  - `people::tests::preview_huy_and_an_despawn_when_live_sessions_sync`
  - `people::tests::initial_snapshot_spawns_workers_seated_not_piled_at_door`
  - `nav::tests::outdoor_dest_uses_registered_spot_finder_world_pos`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "preview_huy_and_an_despawn|initial_snapshot_spawns_workers|outdoor_dest_uses_registered" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement worker lifecycle, `"Huy"`/`"An"` tag, `Wc`/`Sink`/subagents, `TeamLineDash`, `SpotFinder` outdoor registry, and Demo updates**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "people::|nav::|demo::" -- --test-threads=1` -> PASS.

---

### Task 2: Fix Workday Staff Routines, Cleaner/Courier/Guard, Live-Tenure Intern/Farewell & All Outings/Games

**Files:**
- Modify: `crates/station-3d/src/cast/mod.rs`
- Modify: `crates/station-3d/src/cast/staff_roles.rs`
- Modify: `crates/station-3d/src/cast/meals_breaks.rs`
- Modify: `crates/station-3d/src/cast/office_games.rs`
- Modify: `crates/station-3d/src/cast/street_outings.rs`

**Interfaces:**
- Produces:
  - Workday arrival/departure for Director, HR, Accountant, Receptionist; Receptionist altar incense ritual; Cleaner `18:30–19:30` holding `PropKind::Mop` + janitor trolley; scheduled Shopee courier parcel; live-tenure Intern/Farewell replacing static desks 6/7.
  - Full-duration `Karaoke` (no 4s cutoff; remove dead `people.rs:376` array), `Billiards` `ringWay` perimeter aiming, `ComNha` rotating box + `Micro` SFX, `Teatime` tray/bowls, `Duty` plant watering, `Outings` (including `Ministop` `chicken`/`cone`, Long Châu, Mixue), `Nhau` blush + Grab car home, `Photobooth` props + whiteboard strip, `Pickleball` CI rally, `EvSwap` e-scooter + `Beep`/`Coin` SFX (fixing `Mixue` copy-paste bug at `street_outings.rs:416`).

- [ ] **Step 1: Write failing tests across `cast/*.rs`**
  - `cast::staff_roles::tests::cleaner_holds_mop_at_1830_and_staff_leave_on_sunday`
  - `cast::office_games::tests::karaoke_plays_full_song_duration_not_4s`
  - `cast::street_outings::tests::ev_swap_plays_beep_not_mixue_and_outings_support_ministop`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "cleaner_holds_mop|karaoke_plays_full|ev_swap_plays_beep" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement staff, meals, games, and street outing fixes**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "cast::" -- --test-threads=1` -> PASS.

---

### Task 3: Wire All 15 `life_systems` End-to-End (Fire Drill Muster, Lift Flicker, Nap Dim, Quota, Postbox, Weather/Lightning, Photostrips, Trophies)

**Files:**
- Modify: `crates/station-3d/src/life_systems/{mod,altar,drill_lift,seasons_weather,workflow_life}.rs`
- Modify: `crates/station-3d/src/life.rs`
- Modify: `crates/station-app/src/bridge/sync.rs`

**Interfaces:**
- Produces:
  - `FireDrill`: outdoor `muster_point_world()` evacuation, `22s` repeating alarm, red armbands, HR clipboard real roll-call count, Guard extinguisher sweep + `Clap`.
  - `LiftService`: wired live trigger + cabin `light_flicker_off` connected to elevator light + tech toolbox & `"Đã kiểm định"` sticker.
  - `Nap`: `16%` exposure dim + desk doze/blanket + `13:30` wake chime; `Quota`: wired live account exhaustion -> pantry break + reset bell; `Postbox`: `"Hôm nay: {n} lá thư"` dynamic plate + worker letter carry + lift postman; `Weather`: Open-Meteo `precipitation,cloud_cover` + sun attenuation + live `lightning_pulse_strength` light flash + `3,600` rain line streaks; `Photostrips`: 4-frame chibi strips with pushpins; `Trophies`: live milestone confetti/toast/SFX; `day-swaps`: Hùng Kings + 2025/2027.

- [ ] **Step 1: Write failing tests in `life_systems/*.rs`**
  - `life_systems::drill_lift::tests::fire_drill_evacuates_to_outdoor_muster_point_not_lobby`
  - `life_systems::seasons_weather::tests::lightning_pulse_boosts_scene_ambient_and_sky`
  - `life_systems::mod::tests::hung_kings_and_2025_2027_day_swaps_recognized`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "evacuates_to_outdoor_muster|lightning_pulse_boosts|hung_kings_and_2025" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement all 15 life-system connections**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "life_systems::|life::" -- --test-threads=1` -> PASS.

---

### Task 4: Fix Replay Midnight Boundaries, `"snap"` Baseline, `10x..120x` Speeds & `#rp-rec` MP4 Recording

**Files:**
- Modify: `crates/station-3d/src/replay.rs:175-290`
- Modify: `crates/station-app/src/bridge/actions_office.rs`
- Modify: `crates/station-app/src/bridge/capture_media.rs`

**Interfaces:**
- Produces:
  - `local_midnight_range(kind: Today | Yesterday)` using `chrono::Local` `00:00:00`.
  - `compute_snapshot_at` restoring `k == "snap"` baseline sessions; replay speeds `[10.0, 30.0, 60.0, 120.0]` + `REPLAY_MOTION = 2.0`; `fail` (`#FF5A5A`) & `deploy` (`#FFD166`) `sqrt`-scaled heatmap; `UiAction::ToggleReplayRecord` driving `MfMp4Encoder`.

- [ ] **Step 1: Write failing tests in `replay.rs`**
  - `replay::tests::compute_snapshot_applies_baseline_snap_records`
  - `replay::tests::today_and_yesterday_snap_to_local_midnight`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "applies_baseline_snap|snap_to_local_midnight" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement replay baseline, midnight ranges, speeds, heatmap colors, and `#rp-rec` bridge handler**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib replay:: -- --test-threads=1` -> PASS.

---

### Task 5: Calibrate 48 kHz Polyphonic Audio DSP (`12 ms` Attack, Linear Mix, Fresh RNG, `Whistle`/`Clink` & Replay Mute)

**Files:**
- Modify: `crates/station-3d/src/audio.rs:145-390, 685-960`

**Interfaces:**
- Produces:
  - Tone envelope: fixed `12 ms` exponential ramp-in + exponential decay (`vol -> 0.0001`), exact WebAudio gain scale (zero `2x–7.2x` boost, clean linear clamp instead of `tanh` distortion).
  - Fresh seeded RNG per noise/clap call (eliminating byte-identical `OnceLock` buffers).
  - `SfxKind::Whistle` (CSGT pea-whistle AM-modulated `2850 Hz` sine) & `SfxKind::Clink` (*quán nhậu* dual glass chime `2420 + 3680 Hz`).
  - Automatic mute when `ReplayState.active` and `'key'` mute when `reduce_motion == true`.

- [ ] **Step 1: Write failing tests in `audio.rs`**
  - `audio::tests::tone_attack_is_12ms_and_consecutive_claps_differ`
  - `audio::tests::whistle_and_clink_synthesize_non_silent_audio_and_replay_mutes`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "tone_attack_is_12ms|whistle_and_clink" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement DSP calibration, fresh RNG, `Whistle`/`Clink`, and replay/`reduce_motion` mute**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib audio:: -- --test-threads=1` -> PASS.
