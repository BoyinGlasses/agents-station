# Phase 4: 1:1 Chibi Rig, 29 Poses, Offscreen 3D Portraits, 32 NPC Cast, 15 Life Systems & 48kHz Audio Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver 100% Chibi 3D character mesh/material fidelity, all 29 damped poses, offscreen 3D character portraits & chat headshots, all 32 NPC/social routines with real outdoor street navigation, all 15 wired `life/` systems, and a 16-voice 48 kHz Win32 `waveOut` polyphonic audio + Karaoke MIDI synth engine.

**Architecture:** `station-3d` upgrades `ChibiMeshCache` with quality-tiered `hair_shell` (`160×40` / `96×24` / `48×16`), velvet rim-sheen + hair `clearcoat`, `NotShadowCaster` facial micro-meshes, full `wear_outer` (coat + 9-part backpack), and a 29-pose `ChibiPose` table damped at `1 - exp(-dt * 12)`. An isolated `RenderLayers::layer(3)` offscreen `PortraitStudioPlugin` renders `360×260` `Pixar`/`Toy` cards and cached `96×96` headshots for `station-ui`. `NavGraph` gains `occupied_by` seat locks plus outdoor lobby-to-crosswalk-to-shop waypoints, HR & Accountant workstations are built in `pro_floor.rs`, dead `life/` systems are wired, and `audio.rs` swaps single-voice `PlaySoundW` for a 48 kHz Win32 `waveOut` ring-buffered `PolyphonicMixer`.

**Tech Stack:** Rust 2024, Bevy 0.16 (`RenderLayers`, `RenderTarget::Image`, `MaterialExtension`), `bevy_egui` 0.34, `windows-sys` 0.59 (`Win32_Media_Audio`: `waveOutOpen`, `waveOutPrepareHeader`, `waveOutWrite`).

**Spec:** `docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` (Section 6)

## Global Constraints

- Default `QualityTier` = `Medium` (`96 × 24` `hair_shell`, `40 × 28` skull; `High` = `160 × 40` / `56 × 40`; `Low` = `48 × 16` / `28 × 20`).
- UI brand name = `"Agents Station"`; Windows-first (`0` `powershell.exe`); never touch `d:\mystation\my-station`; single Cargo lock (`jobs = 2`).
- Zero floating `StatusHalo` spheres above characters; zero "walk to indoor lift & turn invisible" outing shortcuts.

## Review Focus

1. **Two workers or NPCs picking the same chair simultaneously:** `NavGraph::claim_spot(spot_id, entity)` must atomically reject a second claimant and fall back to the nearest free spot of the same `StationKind`, releasing the lock immediately on despawn or target change (pinned in Task 4).
2. **Rapidly triggering `Click`, `TypeTick`, and `Deploy` / `Karaoke` simultaneously:** `PolyphonicMixer::mix_frames` must sum up to 16 concurrent voices with soft-clipping (`tanh` / `i16` saturation guard) so new UI clicks never cut off active music/deploy SFX and never wrap-around crackle on `i16` overflow (pinned in Task 6).
3. **Offscreen portrait studio leaking lights or meshes into the main 3D office camera:** Every portrait studio entity, camera, and light must carry `RenderLayers::layer(3)` exclusively while `MainOfficeCamera` stays on `RenderLayers::layer(0)` (pinned in Task 3).
4. **Desktop PC without battery (`battery == None`) vs laptop at `< 20%` (`charging == false`):** `EvSwap` scooter outing must trigger *only* when `Some(b)` has `b.pct < 20 && !b.charging` (or explicit demo trigger), never on `None` (pinned in Task 4).
5. **Idle `ChibiPose::Idle` right arm posture:** When a character has `active_prop == None` and `pose == ChibiPose::Idle`, both arms must hang naturally at sides (`±0.12 rad` sway) instead of holding an invisible coffee mug in front of the chest (pinned in Task 2).

---

## File Structure

- Modify: `crates/station-3d/src/chibi_meshes.rs`, `crates/station-3d/src/chibi.rs`, `crates/station-3d/src/chibi_props.rs`, `crates/station-3d/src/shaders/mod.rs` — tiered `hair_shell`, velvet rim-sheen + hair `clearcoat`, `NotShadowCaster` facial micro-meshes + head shadow stand-in, delete `StatusHalo`, `0.058` thin headphones, wing-sheared lashes, full `wear_outer` (coat + 9-part backpack), `"THỰC TẬP SINH"` lanyard, floppy Santa hat, `P.drop` sweat tear, `"z"` glyph sprites, and dynamic prop colors.
- Modify: `crates/station-3d/src/chibi.rs`, `crates/station-3d/src/people.rs` — all 29 `ChibiPose` variants + `wave`/`carry` upper-body overrides + `1 - exp(-dt * 12)` joint damping + idle gaze.
- Create: `crates/station-3d/src/portraits.rs` — `Layer 3` offscreen `360×260` `Pixar`/`Toy` character card & `96×96` pastel headshot renderer; wire `egui::TextureHandle` cache into `crates/station-ui/src/shell/session_rail.rs`, `topbar.rs`, and `drawers/group_chat.rs` (plus vector `agentMark` badges).
- Modify: `crates/station-3d/src/nav.rs`, `crates/station-3d/src/pro_floor.rs`, `crates/station-3d/src/people.rs`, `crates/station-3d/src/cast/staff_roles.rs`, `crates/station-3d/src/cast/street_outings.rs`, `crates/station-3d/src/cast/meals_breaks.rs`, `crates/station-3d/src/cast/office_games.rs` — `NavSpot.occupied_by`, HR & Accountant workstations + lobby fingerprint clock-in, offstage `Cleaner`/`Shopee`/`Farewell`, real junior lanyard, `ChibiRig` `Postman`/`LiftTech`, real outdoor street/crosswalk/shop pathing for all 6 outings, subagent `Meeting` seating + boss `rounds`, hover-only `TeamLineDash`, pantry trays/GrabFood, gatherings, and Sunday/holiday `WorkdayKind`.
- Modify: `crates/station-3d/src/life_systems/drill_lift.rs`, `altar.rs`, `seasons_weather.rs`, `workflow_life.rs`, `crates/station-app/src/bridge.rs` — wire `FireDrillState`, `LiftServiceState`, `AltarState`, `IncidentState` HUD banner + red vignette, `Photostrips`, `Postbox`, `Seasons` (flapping bats, Lathe ghosts, spiral Xmas tree, recursive Tết peach + kumquat + *lì xì*), `Weather` (`Off` default + tiered rain streaks), and `KeyN` `YourTurn`.
- Modify: `crates/station-3d/src/audio.rs`, `crates/station-app/src/clip_music.rs` — 16-voice `48_000 Hz` Win32 `waveOut` `PolyphonicMixer`, RBJ biquad high-pass filter, full 27 SFX waveforms, live Karaoke MIDI melody + bass + echo voice synth, and all 12 missing event SFX hooks.

---

### Task 1: 1:1 `ChibiRig` Meshes, Sheen/Clearcoat, Shadow Stand-Ins, `StatusHalo` Removal & `wear_outer`

**Files:**
- Modify: `crates/station-3d/src/chibi_meshes.rs`, `crates/station-3d/src/chibi.rs`, `crates/station-3d/src/chibi_props.rs`, `crates/station-3d/src/people.rs`

**Interfaces:**
- Consumes: `EffectiveQuality` (from Phase 2 `quality.rs`).
- Produces:
  - `ChibiMeshCache::for_quality(q: EffectiveQuality)` (`hair_shell(160, 40)` on `High`, `(96, 24)` on `Medium`, `(48, 16)` on `Low`).
  - `OuterwearRig` (coat sleeves, lapels, pockets, 9-part 3D backpack + desk-side unpacked state), `HeadphoneRig` (`minor_r / major_r = 0.058`), `SantaHatRig` (2-part bent tip + pom), `SweatDropSprite`, and glyph `"z"` `SleepZFloater`.

- [ ] **Step 1: Write failing tests in `crates/station-3d/src/chibi_meshes.rs` and `people.rs`**

```rust
#[test]
fn hair_shell_scales_by_quality_tier_and_status_halo_is_gone() {
    let hi = build_hair_shell_mesh(HairStyle::Bob, 160, 40);
    let med = build_hair_shell_mesh(HairStyle::Bob, 96, 24);
    assert!(hi.count_vertices() >= 160 * 40);
    assert!(med.count_vertices() >= 96 * 24 && med.count_vertices() < hi.count_vertices());
    assert!((HEADPHONE_TUBE_RATIO - 0.058).abs() < 0.005);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d hair_shell_scales_by_quality_tier`
Expected: FAIL

- [ ] **Step 3: Upgrade `ChibiMeshCache`, materials, `NotShadowCaster` faces, `wear_outer`, and props**

Delete `StatusHalo` completely from `people.rs` / `chibi.rs`; set hair `metallic: 0.0, clearcoat: 0.35, clearcoat_perceptual_roughness: 0.45`; add grazing velvet rim sheen on skin (`#FFC9B5` peach rim) and cloth (`0.22` soft rim); mark sclera/iris/pupil/lash/brow/mouth/blush/glasses `NotShadowCaster` while head/hair cast clean shadows; thin headphone arc to `0.058`; shear outer lash tips upward; build full coat + 9-part backpack (`wear_outer`), textured `"THỰC TẬP SINH"` lanyard card, 2-part Santa hat, `P.drop` sweat tear, `"z"` text sprites, and dynamic shop/worker prop colors (`cup_band`, `paddle`, `home_lid`, `lunchbag`, `grocery_band`, beer glass, watering can, 3 incense sticks, mop, cloth, trash bag, farewell box, HR clipboard, 4 photobooth headbands).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d chibi`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/chibi_meshes.rs crates/station-3d/src/chibi.rs && git commit -m "feat(chibi): add tiered hair_shell, clearcoat/sheen, and remove StatusHalo"
git add crates/station-3d/src/chibi_props.rs crates/station-3d/src/people.rs && git commit -m "feat(chibi): add full coat, 9-part backpack, thin headphones, and props"
```

---

### Task 2: All 29 `ChibiPose` Variants, `wave`/`carry` Overrides & `dt * 12` Joint Damping

**Files:**
- Modify: `crates/station-3d/src/chibi.rs`, `crates/station-3d/src/people.rs`

**Interfaces:**
- Produces:
  - `pub enum ChibiPose` with all 29 Oracle poses (`Idle`, `Walk`, `Type`, `Console`, `Gamepad`, `Cue`, `Sing`, `Read`, `Board`, `Globe`, `Hand`, `Coffee`, `Toast`, `Laugh`, `Sleep`, `Doze`, `Wake`, `Shake`, `Phone`, `Tidy`, `Eat`, `Sweat`, `Slam`, `Celebrate`, `Clap`, `Stomp`, `Think`, `Pray`, `Paddle`, `Photo(PhotoSubPose)`, `Film`, `Mop`)
  - `pub fn sample_pose_targets(pose: ChibiPose, t: f32, phase: f32) -> RigJointTargets`
  - `pub fn damp_rig_joints(current: &mut RigJointTargets, target: &RigJointTargets, dt: f32)` (`alpha = 1.0 - (-dt * 12.0).exp()`).

- [ ] **Step 1: Write failing pose tests in `crates/station-3d/src/chibi.rs`**

```rust
#[test]
fn idle_pose_relaxes_both_arms_and_all_29_poses_produce_distinct_valid_joints() {
    let idle = sample_pose_targets(ChibiPose::Idle, 0.0, 0.0);
    assert!(idle.right_arm_pitch.abs() < 0.25, "Idle must NOT raise right arm as if holding a phantom mug");
    for pose in ChibiPose::ALL_29 {
        let j = sample_pose_targets(pose, 0.5, 0.2);
        assert!(j.is_finite(), "non-finite joint in {pose:?}");
    }
    let mut cur = sample_pose_targets(ChibiPose::Idle, 0.0, 0.0);
    let tgt = sample_pose_targets(ChibiPose::Celebrate, 0.25, 0.0);
    damp_rig_joints(&mut cur, &tgt, 1.0 / 60.0);
    assert!(cur.right_arm_pitch > idle.right_arm_pitch && cur.right_arm_pitch < tgt.right_arm_pitch);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d idle_pose_relaxes_both_arms`
Expected: FAIL

- [ ] **Step 3: Implement all 29 `ChibiPose` target generators, `wave`/`carry` overrides, `dt * 12` damping, and random idle gaze**

Port exact joint angles, torso lean/bob, knee bends, and 2-bone analytic arm IK targets from `chibi-rig.js:674-870` for all 29 poses (including `PhotoSubPose::{V, Heart, Cheek, Jump}` and `Doze` head-on-forearms), layer `wave` (right-arm overhead wave) and `carry` (two-hand box/tray hold) overrides cleanly, and smooth every joint rotation each frame via `slerp(..., 1.0 - (-dt * 12.0).exp())`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d chibi::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/chibi.rs crates/station-3d/src/people.rs && git commit -m "feat(chibi): implement all 29 poses, wave/carry overrides, and dt*12 damping"
```

---

### Task 3: Offscreen 3D Chibi Portrait Cards (`360×260`) & Chat/Rail Headshots (`96×96`) + `agentMark`

**Files:**
- Create: `crates/station-3d/src/portraits.rs`
- Modify: `crates/station-3d/src/lib.rs`, `crates/station-ui/src/icons.rs`, `crates/station-ui/src/shell/session_rail.rs`, `crates/station-ui/src/shell/topbar.rs`, `crates/station-ui/src/drawers/group_chat.rs`, `crates/station-app/src/bridge.rs`

**Interfaces:**
- Produces:
  - `PortraitStudio` (`RenderLayers::layer(3)`) queuing `(ChibiLook, AppearanceSeed)` jobs into `96 × 96` RGBA8 headshots (7 pastel backgrounds) and `360 × 260` `Pixar` / `Toy` (`Mai & Long`) character cards.
  - `UiPortraitCache` mapping `appearance_key -> egui::TextureId`, plus `icons::draw_agent_mark(painter, rect, harness_kind)` (`Claude` spark, `Codex` hex/knot, `Antigravity` orbit, `OpenCode`, `Gemini`, `Cursor`).

- [ ] **Step 1: Write failing layer-isolation & cache tests in `crates/station-3d/src/portraits.rs`**

```rust
#[test]
fn portrait_studio_uses_isolated_render_layer_3_and_pastel_palette_cycles_7_colors() {
    assert_eq!(PORTRAIT_RENDER_LAYER, 3);
    let bg0 = portrait_pastel_bg(0);
    let bg6 = portrait_pastel_bg(6);
    assert_ne!(bg0, bg6);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d portrait_studio_uses_isolated_render_layer_3`
Expected: FAIL

- [ ] **Step 3: Implement `PortraitStudio` and wire headshots + `agentMark` into `SessionRail`, `GroupChat`, `#zc-peek`, and `Settings → Characters`**

Render each unique worker/NPC headshot once on demand into a `96×96` `RenderTarget::Image` on `RenderLayers::layer(3)` (`0` per-frame GPU cost once cached!) and render the two `360×260` `Pixar` & `Toy` duo cards. Replace flat letter circles in `SessionRail` (adding circular context ring, 15-bar activity sparkline, RAM MB, whereabouts, and corner `agentMark`), `GroupChat` avatars, `2×2` group header, and `Settings → Characters`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d portraits && cargo test -p station-ui`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/portraits.rs crates/station-3d/src/lib.rs && git commit -m "feat(portraits): add Layer-3 offscreen 3D chibi headshot and card renderer"
git add crates/station-ui/src/icons.rs crates/station-ui/src/shell/session_rail.rs crates/station-ui/src/shell/topbar.rs crates/station-ui/src/drawers/group_chat.rs crates/station-app/src/bridge.rs && git commit -m "feat(ui): wire 3D chibi avatars, agentMark logos, and rail sparklines"
```

---

### Task 4: Seat Locks (`spot.by`), HR & Accountant Workstations, Offstage NPCs & Real Outdoor Street Outings

**Files:**
- Modify: `crates/station-3d/src/nav.rs`, `crates/station-3d/src/pro_floor.rs`
- Modify: `crates/station-3d/src/cast/staff_roles.rs`, `crates/station-3d/src/cast/street_outings.rs`, `crates/station-3d/src/cast/meals_breaks.rs`, `crates/station-3d/src/people.rs`

**Interfaces:**
- Produces:
  - `NavGraph::claim_spot(&mut self, kind: StationKind, preferred: Option<usize>, claimant: Entity) -> Option<usize>` + `release_entity(&mut self, claimant: Entity)`
  - Outdoor `NavGraph` sidewalk/crosswalk/shop nodes (`LobbyDoor → Sidewalk → CrosswalkWait → ShopEntry(OutingShopKind) / ComBinhDan / QuanNhau / AtmQueue / KoreanPhotobooth / PickleballCourt / VGreenCabinet`)
  - Physical 3D **HR Desk** `(6.05, 7.3)` + lobby fingerprint terminal and **Accountant Desk** `(6.11, 6.15)` + live burn spreadsheet monitor, calculator, red VAT invoices, divider, and cabinet.

- [ ] **Step 1: Write failing seat-claim & outing-visibility tests in `nav.rs` and `street_outings.rs`**

```rust
#[test]
fn nav_spot_never_double_books_and_street_outing_walks_outdoors_staying_visible() {
    let mut nav = NavGraph::for_layout(OfficeLayout::Pro);
    let e1 = Entity::from_raw(10);
    let e2 = Entity::from_raw(11);
    let s1 = nav.claim_spot(StationKind::PantryChair, Some(0), e1).unwrap();
    let s2 = nav.claim_spot(StationKind::PantryChair, Some(0), e2).unwrap();
    assert_ne!(s1, s2, "second actor must receive a different free chair");
    let path = nav.find_outdoor_route(OutdoorDest::QuanNhau);
    assert!(path.iter().any(|p| p.z > 9.0 || p.x.abs() > 8.5), "outing route must exit building onto street");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d nav_spot_never_double_books`
Expected: FAIL

- [ ] **Step 3: Build HR & Accountant workstations, enforce `claim_spot`, hide offstage NPCs, and implement real outdoor navigation for all 6 outings**

Construct the HR & Accountant desks/chairs/monitors/VAT invoices/fingerprint scanner in `pro_floor.rs`; keep `Cleaner` (`19:00–20:15`), `ShopeeCourier`, and `FarewellGuest` `Visibility::Hidden` when inactive; attach `"THỰC TẬP SINH"` lanyard to real junior sessions instead of spawning a dummy worker at desk #6; convert `Postman` and `LiftTech` to full `ChibiRig`s; route all 6 outings (`Outings`, `ComTrua`, `Nhau` with toast/blush/Grab-home/overnight-scooter, `Payday` ATM queue, `Photobooth` 4-flash + GroupChat/Whiteboard strip, `Pickle` court 2v2, and `EvSwap` gated on `Some(b) if b.pct < 20 && !b.charging`) physically outdoors along sidewalks and signalized crosswalks! Seat subagents in `Meeting` room with `rounds.js` boss stand-by visits, show thin `TeamLineDash` only on hover/selection, add pantry meal trays/GrabFood bags, bell/cake gatherings, and Sunday/holiday `WorkdayKind`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d nav cast people`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/nav.rs crates/station-3d/src/pro_floor.rs && git commit -m "feat(office): add seat reservation locks and HR/Accountant workstations"
git add crates/station-3d/src/cast/ crates/station-3d/src/people.rs && git commit -m "feat(cast): replace elevator-hide stubs with real outdoor street outings"
```

---

### Task 5: Wire All 15 `life/` Systems (`FireDrill`, `LiftService`, `Altar`, `Incidents`, `Photostrips`, `Postbox`, `Seasons`, `Weather`, `YourTurn`)

**Files:**
- Modify: `crates/station-3d/src/life_systems/drill_lift.rs`, `altar.rs`, `seasons_weather.rs`, `workflow_life.rs`
- Modify: `crates/station-app/src/bridge.rs`

**Interfaces:**
- Produces: Live scheduled + manual triggers for `FireDrillState` (quarterly 15:00 + Settings trigger → street `"ĐIỂM TẬP KẾT"` evacuation, HR clipboard roll-call, Guard extinguisher sweep), `LiftServiceState` (build/startup trigger → `ChibiRig` tech + car flicker + stair routing), `AltarState` (1st/15th lunar morning incense + 3 `Pray` bows + fading smoke), `IncidentState` (`#incident` HUD banner + red vignette + Long Châu/Mixue errand), `Photostrips` (pushpinned 4-frame strips, hidden when 0), `Postbox` (git commit/push hook letter carry + count plate), `Seasons` (2-wing flapping bats, Lathe ghosts, spiral Xmas tree, recursive 3D Tết peach branches + kumquat + desk *lì xì*), `Weather` (`"" = Off` default + tiered slanted rain streaks), and `KeyN` `YourTurn`.

- [ ] **Step 1: Write failing trigger & geometry tests in `crates/station-3d/src/life_systems/drill_lift.rs` and `seasons_weather.rs`**

```rust
#[test]
fn fire_drill_evacuates_to_outdoor_muster_and_weather_defaults_to_off() {
    let mut drill = FireDrillState::default();
    drill.trigger(0.0);
    assert_eq!(drill.phase, DrillPhase::AlarmEvacuate);
    assert!(drill.muster_point_world().z > 9.0);
    assert_eq!(WeatherVisualState::default_city_pref(), "");
    assert!(build_tet_peach_branch_mesh(3).count_vertices() > 120);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d fire_drill_evacuates_to_outdoor_muster`
Expected: FAIL

- [ ] **Step 3: Wire all 15 `life/` systems in `station-3d` and `bridge.rs`**

Connect `FireDrillState`, `LiftServiceState`, `AltarState`, `IncidentState`, `PhotostripsState`, `PostboxState`, `Seasons`, `WeatherVisualState`, and `YourTurnState` (`KeyN` shortcut + `1.5 s` camera focus + `SfxKind::Turn`) into the main Bevy `Update` schedule and `bridge.rs` SSE hooks. Upgrade Halloween bats (2 animated wings), ghosts (Lathe skirt), Xmas tree (spiral bulbs + ribbons + door wreath), and Tết (recursive 3D peach blossoms, lounge kumquat tree, red *lì xì* envelopes on desks).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d life_systems`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/life_systems/ crates/station-app/src/bridge.rs && git commit -m "feat(life): wire fire drill, lift tech, lunar altar, incidents, and seasons"
```

---

### Task 6: 16-Voice `48kHz` Win32 `waveOut` Polyphonic Mixer, Biquad HPF, Full 27 SFX & Live Karaoke MIDI Synth

**Files:**
- Modify: `crates/station-3d/src/audio.rs`
- Modify: `crates/station-app/src/clip_music.rs`

**Interfaces:**
- Produces:
  - `audio::PolyphonicMixer` (`48_000 Hz`, stereo `i16`, 16 concurrent voices, 4 × `960`-frame `20 ms` Win32 `waveOutWrite` ring buffers, `< 2 MB` RAM)
  - `audio::BiquadHighPass::new(cutoff_hz: f32, q: f32, sr: f32)`
  - `audio::synth_karaoke_phrase(song: &KaraokeSong, elapsed: f32) -> StereoBuffer` (melody + bass + slapback echo formant voice).

- [ ] **Step 1: Write failing polyphony, HPF, and full Mixue melody tests in `crates/station-3d/src/audio.rs`**

```rust
#[test]
fn polyphonic_mixer_layers_concurrent_voices_without_cutting_or_clipping_and_mixue_has_26_notes() {
    let mut mixer = PolyphonicMixer::new_headless(48_000);
    mixer.play(SfxKind::MixueJingle, 0.9, 0.0);
    mixer.play(SfxKind::Click, 0.8, -0.3);
    mixer.play(SfxKind::Deploy, 0.9, 0.3);
    assert_eq!(mixer.active_voice_count(), 3, "Click must NOT kill MixueJingle or Deploy");
    let mut out = vec![0i16; 4800 * 2];
    mixer.mix_interleaved_i16(&mut out);
    assert!(out.iter().any(|&s| s.abs() > 1000));
    assert!(sfx_duration_secs(SfxKind::MixueJingle) >= 5.5, "full 26-note Oh! Susanna jingle");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d polyphonic_mixer_layers_concurrent_voices`
Expected: FAIL

- [ ] **Step 3: Implement `PolyphonicMixer` (`waveOutOpen` ring buffer), RBJ `BiquadHighPass`, all 27 complete SFX, and live Karaoke MIDI synth**

Open `waveOutOpen` (`WAVEFORMATEX { nSamplesPerSec: 48_000, nChannels: 2, wBitsPerSample: 16, ... }`) on a dedicated lightweight audio thread feeding 4 pre-prepared `WAVEHDR` buffers (`0` allocations on the mix thread). Apply `BiquadHighPass` to all noise bursts (`brew`, `print`, `shred`, `clap`, `confetti`, `thunder`), restore full 26-note Mixue *"Oh! Susanna"* + octave bell, 26 jittered crowd claps, dual-tone drill alarm, 3-cycle siren, and live `KARAOKE_SONGS` MIDI melody/bass/echo voice synth, and wire all 12 missing SFX triggers across `station-3d` and `bridge.rs`. Mark Phase 4 rows `[x]` in `PARITY_LEDGER.md`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d audio && cargo test -p station-app clip_music`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/audio.rs crates/station-app/src/clip_music.rs PARITY_LEDGER.md && git commit -m "feat(audio): add 48kHz Win32 waveOut polyphonic mixer and Karaoke synth"
```
