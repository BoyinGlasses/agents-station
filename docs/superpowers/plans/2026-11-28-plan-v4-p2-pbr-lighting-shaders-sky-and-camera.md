# Plan 2: 100% PBR Lighting, Night Mode, IBL, Sky/Fog, Custom WGSL Shaders & Camera/FP Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (STRICTLY SEQUENTIAL — NEVER concurrent `cargo` or GPU captures). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate every visual rendering, lighting, shader, fog, material, and camera/picking discrepancy between `khanh020905/my-office` (`Three.js`) and `station-3d` (`Bevy 0.16 / wgpu`), fixing dark night mode, harsh daytime contrast, plastic chibi hair, grey Beach/Countryside fog smog, dead `ShopInteriorMaterial`, non-uniform `hover_outline.wgsl`, particle steam/smell effects, and picking/FP gaps.

**Architecture:** Calibrate Bevy's physically-based EV100/lumen pipeline (`lights.rs`, `ibl.rs`, `sky.rs`, `quality.rs`) mathematically to match `Three.js` `RoomEnvironment` + `HemisphereLight` + `ACESFilmic` (`exposure / 0.6`) + `decay = 1` interior washes, add a lightweight `VelvetSheenExtension` (`MaterialExtension`) for chibi skin/cloth/hair, wire `ShopInteriorMaterial` directly onto walk-in shop interiors, and move `hover_outline.wgsl` extrusion to world space.

**Tech Stack:** Rust 2024, Bevy 0.16 (`bevy_pbr`, `bevy_core_pipeline`, `bevy_render`), WGSL.

**Spec:** `docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md` (§1–§3)

## Global Constraints

- **Ultra-Low-RAM Rule:** `.cargo/config.toml` `jobs = 1`, `codegen-units = 4`. Test ONLY `station-3d`: `cargo test -j 1 -p station-3d --lib <filter> -- --test-threads=1`. Check free RAM before any single-scene `--capture-scene`.
- **Desktop Default Quality = `High`** (`2048²` shadows, `4×` MSAA, Night `Bloom` ON, `160×40` hair shell) with `Auto` step-down (`> 42 ms` over `4 s`).
- **Golden Visual Reference:** `khanh020905/my-office` (`src/office/scene/{renderer,lights,blocks,quality}.js`, `core/loop.js`, `interact/*.js`) and `artifacts/oracle-*.png`.
- **Ultra-Atomic Commits:** 1 concern per Conventional Commit (`<= 72 chars`).

## Review Focus

1. **Frame-0 Night Capture & Demo Offline Room Lighting:** `update_room_lamps_system` MUST evaluate occupancy immediately on frame 0 (`sample_timer = 0.0` with dirty flag) AND include `PreviewCastWorker` so offline/capture night scenes illuminate occupied rooms instead of dimming to `low_lumens` (pinned in Task 1).
2. **Double-Shifted `DistanceFog` When Camera Pitches Low:** `sky.rs` MUST NOT mutate `DistanceFog` every frame or add its own polar `extra` offset; `camera.rs::hold_above_ground` alone shifts fog start/end cleanly from a single base range (pinned in Task 3).
3. **Non-Uniformly Scaled Meshes Under `HoverOutlineMaterial`:** A thin `0.045 m` table leg and a `3.25 m` whiteboard sharing `unit_box` MUST both extrude an exact `0.042 m` world-space outline (pinned in Task 4).
4. **Custom Shader Material Leak Across Layout / 2D Switches:** `unload_full_office_world` MUST clear `Assets<CupSteamMaterial>`, `Assets<HoverOutlineMaterial>`, `Assets<ShopInteriorMaterial>`, and `Assets<VelvetSheenMaterial>` so repeated 3D↔2D cycles leak `0` handles (pinned in Task 4).
5. **HQ Server Camera Preset Zoom Snap-Back:** Scrolling mouse wheel once while on HQ `Server` preset (`zoom = 3.3`) MUST NOT snap zoom backwards to `2.8`; `max_zoom` MUST equal `3.4 / base_zoom` (`3.4` Cozy, `4.25` Pro, `6.07` HQ) (pinned in Task 5).

---

## File Structure

- Modify: `crates/station-3d/src/quality.rs`, `crates/station-3d/src/lights.rs`, `crates/station-3d/src/ibl.rs`, `crates/station-3d/src/furniture.rs` — Desktop `High` default, Day/Night lux/lumens/IBL calibration, `shadow_normal_bias = 0.05`, `PreviewCastWorker` room occupancy, 5th terrace `PointLight`, softer IBL specular lobes.
- Modify: `crates/station-3d/src/palette.rs`, `crates/station-3d/src/lib.rs`, `crates/station-3d/src/shaders/{mod.rs,velvet_sheen.wgsl}` — Charlie/Fresnel velvet sheen on chibi skin/fabric/hair, non-plastic hair (`clearcoat: 0.08, reflectance: 0.28`, warm `specular_tint`), calibrated `ChibiCloseupPlugin` (exact `DAY_EV100`, 0 close point lights, 0 daytime bloom), pre-compensated `toneMapped: false` unlit screens (`LinearRgba::splat(1.35)`).
- Modify: `crates/station-3d/src/sky.rs`, `crates/station-3d/src/camera.rs`, `crates/station-app/src/main.rs` — HDR-compensated `DistanceFog`, view-up screen-space 3-stop sky gradient, remove duplicate fog shift & per-frame `DistanceFog` writes, restore scenic capture framing (`viewport_height ~ 24.0`).
- Modify: `crates/station-3d/src/shaders/{hover_outline.wgsl,shop_interior.wgsl,cup_steam.wgsl,mod.rs}`, `crates/station-3d/src/street/shops_walkin.rs`, `crates/station-3d/src/props_detail/{microwave,shredder_cups}.rs`, `crates/station-canvas2d/src/office_surfaces.rs` — world-space `hover_outline.wgsl`, live `ShopInteriorMaterial` (`diffuse * glow`) attached to walk-in shop interiors, textured 3-stroke `cup_steam.wgsl`, rising 3D coffee puffs, rising olive-green `#80965C` microwave smell billboards, custom material asset cleanup on unload.
- Modify: `crates/station-3d/src/camera.rs`, `crates/station-3d/src/interact.rs`, `crates/station-3d/src/street/traffic.rs`, `crates/station-3d/src/people.rs`, `crates/station-app/src/bridge/labels.rs` — ortho `near: 0.1`, polar `[0.55, 1.15]`, `max_zoom = 3.4 / base_zoom`, remove invented 30s idle yaw drift, unlit HDR `SelectionRing`, pickable `SubagentWorker`/`OfficeStaffNpc`/`PreviewCastWorker`, `Pickable::IGNORE` on backdrop/hair meshes, FP crosswalk `set_walker` traffic stop + worker look/wave + `fov` zoom + full `ObstacleGrid`, frozen `PlaceCard` anchor + `ZoneChip` wall occlusion & furniture hover outline.

---

### Task 1: Calibrate Day/Night Lighting, `ROOM_LAMPS` Occupancy, 5th Terrace Light & Desktop `High` Quality Default

**Files:**
- Modify: `crates/station-3d/src/quality.rs:10-45`
- Modify: `crates/station-3d/src/lights.rs:10-55, 150-165, 326-476`
- Modify: `crates/station-3d/src/ibl.rs:120-165`
- Modify: `crates/station-3d/src/furniture.rs:345-375, 1050-1070`

**Interfaces:**
- Produces:
  - `QualityTier::default() == QualityTier::High` (`2048` shadow map, `Msaa::Sample4`, `bloom: true`, `160×40` hair shell).
  - `NIGHT_SUN_LUX = 4_400.0`, `DAY_IBL_INTENSITY = 1_250.0`, `NIGHT_IBL_INTENSITY = 420.0`, `DAY_AMBIENT_BRIGHTNESS = 280.0`, `ROOM_LAMP_ZONES` `high_lumens = 250_000.0` (`range: 10.5, radius: 0.45`), `low_lumens = 65_000.0` (`lobby: 140_000.0`), `shadow_normal_bias = 0.05`.
  - `RoomLampOccupancyState` evaluating frame-0 immediately & querying `PreviewCastWorker` alongside live workers/subs/staff.
  - 5th terrace `PointLight` at `(3.4, 1.6, if hq { 27.2 } else { 10.2 })`.

- [ ] **Step 1: Write failing tests in `lights.rs` and `quality.rs`**
  - `quality::tests::desktop_default_is_high_with_night_bloom_and_2048_shadows`
  - `lights::tests::night_ratio_matches_oracle_52pct_and_frame0_counts_preview_workers`
  - `furniture::tests::pro_and_hq_spawn_fifth_terrace_night_point_light`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "desktop_default_is_high|night_ratio_matches|fifth_terrace_night" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement light/IBL/quality calibration, frame-0 `PreviewCastWorker` occupancy, softened `ibl.rs` `powf(5.0)` lobes, and 5th terrace `PointLight`**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "lights::|quality::|ibl::|fifth_terrace_night" -- --test-threads=1` -> PASS.

---

### Task 2: Fix Chibi Velvet Sheen / Non-Plastic Hair, `toneMapped: false` Unlit Screens & `ChibiCloseupPlugin` Rig

**Files:**
- Create: `crates/station-3d/src/shaders/velvet_sheen.wgsl`
- Modify: `crates/station-3d/src/shaders/mod.rs`
- Modify: `crates/station-3d/src/palette.rs:300-440`
- Modify: `crates/station-3d/src/lib.rs:582-765`

**Interfaces:**
- Produces:
  - `MaterialFinish::Hair`: `clearcoat: 0.08`, `reflectance: 0.28`, `specular_tint: lighten(hair_col, 0.4)`, zero fake `Skin` emissive.
  - `VelvetSheenExtension` (`MaterialExtension`) adding grazing-angle Charlie/Fresnel rim sheen (`skin: 0.45 #FF9E80`, `fabric: 0.70 lighten(c, 0.55)`, `hair: 0.60 lighten(c, 0.40)`).
  - `WorldPalette::textured_unlit_screen` applying `LinearRgba::splat(1.35)` ACES pre-compensation for `toneMapped: false` surfaces.
  - `ChibiCloseupPlugin` using `Exposure { ev100: DAY_EV100 }`, `0` close-range point lights, `0` daytime bloom.

- [ ] **Step 1: Write failing tests in `palette.rs` and `lib.rs`**
  - `palette::tests::hair_material_uses_soft_low_clearcoat_and_tinted_specular`
  - `lib::tests::chibi_closeup_camera_has_day_ev100_and_no_daytime_bloom`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "hair_material_uses_soft|chibi_closeup_camera" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement `velvet_sheen.wgsl`, update `palette.rs`, and fix `ChibiCloseupPlugin`**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "palette::|chibi_closeup_camera" -- --test-threads=1` -> PASS.

---

### Task 3: Fix Beach/Countryside HDR Fog Smog, 2D Screen-Space Sky Gradient & Double-Shifted Fog Bug

**Files:**
- Modify: `crates/station-3d/src/sky.rs:25-210`
- Modify: `crates/station-3d/src/camera.rs:1050-1095`
- Modify: `crates/station-app/src/main.rs:50-70`

**Interfaces:**
- Produces:
  - `backdrop_fog(backdrop, night)` pre-multiplying daytime linear fog RGB by `1.75x` so post-`AcesFitted` output renders clean `#D2E6F1` (Beach), `#D6E4D3` (Country), `#DCE4EC` (City) with zero grey smog.
  - View-up sky gradient sampling top `#6F9DCC -> #B5CCE0 -> #E2EAF0` cleanly under isometric ortho rays.
  - Single-owner dynamic fog backoff in `camera.rs::hold_above_ground` (`sky.rs` writes fog ONLY when `backdrop`/`night`/`weather` changes).
  - `frame_scenic_backdrop_camera` using `viewport_height = 24.0` matching Oracle zoom.

- [ ] **Step 1: Write failing tests in `sky.rs` and `camera.rs`**
  - `sky::tests::daytime_beach_fog_post_aces_matches_bright_pastel_cyan`
  - `camera::tests::low_polar_tilt_shifts_fog_only_once`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "daytime_beach_fog|shifts_fog_only_once" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement HDR-compensated fog, view-up sky gradient, dirty-checked `sky.rs`, and scenic capture framing**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "sky::|shifts_fog_only_once" -- --test-threads=1` -> PASS.

---

### Task 4: Fix `hover_outline.wgsl` World-Space Extrusion, Wire Live `ShopInteriorMaterial`, Textured `cup_steam.wgsl`, Coffee/Microwave Effects & Unload Cleanup

**Files:**
- Modify: `crates/station-3d/src/shaders/hover_outline.wgsl`
- Modify: `crates/station-3d/src/shaders/shop_interior.wgsl`
- Modify: `crates/station-3d/src/shaders/cup_steam.wgsl`
- Modify: `crates/station-3d/src/shaders/mod.rs`
- Modify: `crates/station-3d/src/street/shops_walkin.rs:1150-1410`
- Modify: `crates/station-3d/src/furniture.rs:1465-1505`
- Modify: `crates/station-3d/src/props_detail/{microwave,shredder_cups}.rs`
- Modify: `crates/station-canvas2d/src/office_surfaces.rs` (64×128 3-stroke blurred steam texture)
- Modify: `crates/station-3d/src/lib.rs:430-460`

**Interfaces:**
- Produces:
  - `hover_outline.wgsl` computing `world_pos = mesh_position_local_to_world(...)` and `world_normal = normalize(mesh_normal_local_to_world(...))` before `world_pos.xyz + world_normal * outline.params.x`.
  - `shop_interior.wgsl` adding `pbr_input.material.base_color.rgb * glow` (`0.55` day / `0.85` night / `0.04` closed) and attached to every walk-in `ShopInteriorMesh` in `shops_walkin.rs`.
  - Coffee machine spawning 9 rising `Sphere` puffs (`r = 0.12`); Microwave spawning 6 rising camera-facing olive-green (`#80965C`) wavy smell sprites; `cup_steam.wgsl` sampling the blurred 3-stroke `64×128` texture.
  - `unload_full_office_world` clearing all custom material `Assets<T>` maps (`0` leaks).

- [ ] **Step 1: Write failing tests**
  - `shaders::tests::hover_outline_extrudes_in_world_space_after_scale`
  - `street::shops_walkin::tests::walkin_interiors_use_shop_interior_material`
  - `lib::tests::unload_world_clears_custom_shader_material_assets`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "extrudes_in_world_space|use_shop_interior_material|clears_custom_shader" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement shader fixes, wire `ShopInteriorMaterial`, add coffee puffs + green microwave smell + textured `cup_steam`, and clear custom assets on unload**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "shaders::|shops_walkin::|clears_custom_shader" -- --test-threads=1` -> PASS.

---

### Task 5: Exact Ortho Camera Clamps, Remove Idle Auto-Orbit, Fast Picking (`Pickable::IGNORE`), Unlit HDR Rings, FP Crosswalk Stop & Frozen `PlaceCard`

**Files:**
- Modify: `crates/station-3d/src/camera.rs:30-185, 680-740, 895-915, 1345-1475`
- Modify: `crates/station-3d/src/interact.rs:95-230, 325-370, 500-550`
- Modify: `crates/station-3d/src/street/traffic.rs` (crosswalk `walker_pos: Option<Vec2>` stop hook)
- Modify: `crates/station-3d/src/people.rs` (worker head-turn & wave on FP proximity)
- Modify: `crates/station-app/src/bridge/labels.rs` (freeze `PlaceCard.screen_anchor` at open, wall-plane occlusion dim for `ZoneChip`, sync `ZoneChip` hover to 3D furniture outline)

**Interfaces:**
- Produces:
  - Ortho `near: 0.1`, polar `[0.55, 1.15]` (unlocked in `photo_mode`), `max_zoom = 3.4 / base_zoom`, zero idle yaw drift.
  - `SelectionRing`: `unlit: true`, `LinearRgba::new(0.3, 2.2, 1.0, 0.9)`, `scale = 1.0 + (t * 4.0).sin() * 0.06`.
  - Pickable `LiveSessionWorker`, `SubagentWorker` (`0.8x` ring), `OfficeStaffNpc`, `PreviewCastWorker`; `Pickable::IGNORE` on backdrop/street/wall/floor/hair meshes.
  - `FirstPersonController`: `ObstacleGrid` covering plants/lamps/seasonal trees/coffee tables, zoom buttons adjusting FP `fov` (`40°..90°` `±8°`), `StreetTrafficState::walker_pos` halting street vehicles at crosswalks, nearby idle workers waving.

- [ ] **Step 1: Write failing tests in `camera.rs` and `interact.rs`**
  - `camera::tests::hq_max_zoom_exceeds_server_preset_and_idle_does_not_drift_yaw`
  - `interact::tests::selection_ring_is_unlit_hdr_and_subagents_are_pickable`
  - `camera::tests::fp_walker_sets_street_crosswalk_stop_and_fov_zooms`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "hq_max_zoom|selection_ring_is_unlit|fp_walker_sets" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement camera clamps, remove auto-orbit, optimize picking, add FP interactions, and freeze `PlaceCard` anchor**
- [ ] **Step 4: Run `station-3d` tests sequentially & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "camera::|interact::" -- --test-threads=1` -> PASS.
  Run RAM pre-flight check, then single-scene visual spot-check ONLY for `pro`, `pro-night`, `pro-beach`, `chibi-closeup` (one process at a time!).
