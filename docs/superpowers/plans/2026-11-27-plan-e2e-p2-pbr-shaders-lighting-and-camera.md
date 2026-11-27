# Phase 2: 1:1 PBR Pipeline, Custom WGSL Shaders, Quality Tiers, Lighting, Fog & Camera Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Achieve 100% 3D rendering, shader, material, lighting, shadow, sky/fog, quality-tier (`Default = Medium`), camera, first-person, and stage-interaction fidelity with the Golden Oracle Web renderer.

**Architecture:** `station-3d` gains a `QualityTier` resource (`Auto`, `High`, `Medium` [Default], `Low`), a 7-mip roughness-convolved `OfficeIbl` cubemap generator with smooth hemisphere diffuse, 3 custom Bevy 0.16 `.wgsl` `Material` / `MaterialExtension` pipelines (`hover_outline`, `cup_steam`, `shop_interior`), beveled `rounded_box_mesh` + CPU mipmap/anisotropy helpers, calibrated day/night + per-room `ROOM_LAMPS` + weather lighting, 3-stop sky gradient + `DistanceFog`, and exact orthographic/first-person camera math with playable `TvGames` & `Billiards`.

**Tech Stack:** Rust 2024, Bevy 0.16 (`bevy_pbr`, `MaterialExtension`, `AsBindGroup`, `DistanceFog`, `Bloom`, `CascadeShadowConfig`), WGSL, `station-canvas2d`, `windows-sys` 0.59 (`SPI_GETCLIENTAREAANIMATION`).

**Spec:** `docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` (Sections 2 & 4)

## Global Constraints

- Default `QualityTier` = **`Medium`** (`prefs["quality"]` default `"medium"`), with **`Auto`, `High`, `Medium`, `Low`** all selectable and live-applied at runtime.
- UI brand name = `"Agents Station"`; Windows-first (`0` `powershell.exe` spawns); never touch `d:\mystation\my-station`.
- Single Cargo lock (`target-dir = "D:/mystation/cargo-target"`, `jobs = 2`).
- Never combine `unlit: true` with HDR `emissive > 1.0` on any material meant to bloom.

## Review Focus

1. **Rough skin/fabric (`perceptual_roughness = 0.75`) reflecting razor-sharp softbox rectangles:** Mip `4` (`4 × 4`) and mip `5` (`2 × 2`) of `OfficeIbl` must have strictly lower peak-to-mean luminance contrast than mip `0` (`64 × 64`) so rough surfaces sample smooth ambient sheen instead of plastic mirror spots (pinned in Task 2).
2. **Narrow stage viewport when a right-hand Drawer opens (`aspect = 0.85 < 1.364`):** `ortho_frustum_height(layout, aspect, zoom)` must switch to `2.0 * (12.0 / aspect) / (base_zoom * zoom)` so the left/right edges of the office are never clipped off-screen (pinned in Task 6).
3. **Entering Photo Mode then exiting back to normal 3D view:** Unlocking polar `[0.05, 1.52]` and zoom `[0.3, 6.0]` in Photo Mode must smoothly clamp back to standard bounds (`polar [0.35, 1.32]`, `zoom [0.55, 2.8]`, `keep_near`) upon exiting Photo Mode without leaving the camera underground (pinned in Task 6).
4. **First-person player walking diagonally into outer office corners or terrace railings:** `ObstacleGrid::try_move_circle` must slide cleanly along `X` or `Z` axes independently without tunneling through outer perimeter walls or booths (pinned in Task 7).
5. **Rapidly hovering across multi-mesh props and unhovering:** `HoverOutlinePlugin` must restore every child mesh's original material handle / remove shell entities cleanly on `Pointer<Out>` or rebuild so no prop stays permanently glowing orange (pinned in Task 4).

---

## File Structure

- Create: `crates/station-3d/src/quality.rs` — `QualityTier` (`Auto`, `High`, `Medium` [Default], `Low`), `ResolvedQualitySpec`, adapter auto-detection, and sustained `> 42 ms` auto-stepdown monitor.
- Modify: `crates/station-app/src/fps.rs`, `crates/station-app/src/gpu.rs`, `crates/station-app/src/main.rs` — motion-aware `60/30/20/8/2/0 FPS` governor and Win32 `SPI_GETCLIENTAREAANIMATION` `reduce_motion` detector.
- Modify: `crates/station-3d/src/ibl.rs` — 7-level (`64..1`) roughness-convolved GGX specular cubemap + `HemisphereLight` wrap diffuse irradiance.
- Modify: `crates/station-3d/src/lights.rs`, `crates/station-3d/src/street/city_grid.rs`, `crates/station-3d/src/street/country_beach.rs` — fix `unlit` + `emissive` bloom bug, `#FFE6C7` day sun, shadow bias `0.45`, calibrated night `PointLight` + `ROOM_LAMPS` `0.25 s` occupancy dimmer, weather cloud/lightning/thunder & nap dimming, day-off bollards/booth bulbs.
- Create: `crates/station-3d/src/shaders/mod.rs`, `crates/station-3d/src/shaders/hover_outline.wgsl`, `crates/station-3d/src/shaders/cup_steam.wgsl`, `crates/station-3d/src/shaders/shop_interior.wgsl` — 3 custom WGSL shaders + Bevy `Material` registrations.
- Modify: `crates/station-3d/src/palette.rs`, `crates/station-3d/src/backdrops.rs` — `rounded_box_mesh`, `rug_mesh`, and `image_with_mipmaps` (`anisotropy_clamp: 8`).
- Create: `crates/station-3d/src/sky.rs` — 3-stop vertical sky gradient dome + dynamic per-backdrop/weather `DistanceFog`.
- Modify: `crates/station-3d/src/layout.rs`, `crates/station-3d/src/camera.rs`, `crates/station-3d/src/interact.rs`, `crates/station-ui/src/shell/stage_overlays.rs`, `crates/station-app/src/bridge.rs` — exact ortho sizing, HQ offset `[19,23,19]`, glide/inertia/`zoom_to_cursor`/`keep_near`/Photo unlock, FP `ObstacleGrid` + `KeyE` activation + live `TvGamesSim::step_with_input` + Billiards aim line/NPC, people-only `SelectionRing`/`HoverRing`, `.ptip`, and 3D-projected `PlaceCard` (`window`, `door`, `printer`, `wc`).

---

### Task 1: `QualityTier` (`Default = Medium` + `Auto/High/Low`) & Motion-Aware FPS Governor

**Files:**
- Create: `crates/station-3d/src/quality.rs`
- Modify: `crates/station-3d/src/lib.rs`
- Modify: `crates/station-app/src/fps.rs`, `crates/station-app/src/gpu.rs`, `crates/station-app/src/main.rs`

**Interfaces:**
- Produces:
  - `QualityTier::{Auto, High, Medium, Low}` (`Default` = `QualityTier::Medium`), `QualityTier::resolve(self, adapter_kind: AdapterClass, host_ram_mb: u64) -> EffectiveQuality` (`High | Medium | Low`)
  - `QualityProfile { msaa_samples: u32, shadow_map_size: usize, city_shadows: bool, full_res_atlases: bool, bloom: bool, hair_ni_nj: (usize, usize), city_half_extent: (i32, i32), max_vehicles: usize, rain_streaks: usize }`
  - `fps::target_fps(state: FpsActivityInputs) -> u32` (`60 | 30 | 20 | 8 | 2 | 0`) + `fps::os_prefers_reduced_motion() -> bool`.

- [ ] **Step 1: Write failing tests in `crates/station-3d/src/quality.rs` and `crates/station-app/src/fps.rs`**

```rust
#[test]
fn default_quality_is_medium_and_all_four_tiers_resolve_exact_profiles() {
    assert_eq!(QualityTier::default(), QualityTier::Medium);
    assert_eq!(QualityTier::from_pref_str(""), QualityTier::Medium);
    assert_eq!(QualityTier::Auto.resolve(AdapterClass::Discrete { vram_mb: 6144 }, 16384), EffectiveQuality::High);
    assert_eq!(QualityTier::Auto.resolve(AdapterClass::Integrated, 8192), EffectiveQuality::Medium);
    assert_eq!(QualityTier::Auto.resolve(AdapterClass::Software, 8192), EffectiveQuality::Low);
    assert_eq!(EffectiveQuality::High.profile().shadow_map_size, 2048);
    assert_eq!(EffectiveQuality::Medium.profile().shadow_map_size, 1536);
    assert!(!EffectiveQuality::Low.profile().bloom);
}

#[test]
fn fps_governor_steps_60_30_20_8_2_0_by_motion_and_focus() {
    assert_eq!(target_fps(FpsActivityInputs { minimized: true, ..Default::default() }), 0);
    assert_eq!(target_fps(FpsActivityInputs { focused: true, camera_moving: true, ..Default::default() }), 60);
    assert_eq!(target_fps(FpsActivityInputs { focused: true, actors_walking: true, ..Default::default() }), 30);
    assert_eq!(target_fps(FpsActivityInputs { focused: true, ..Default::default() }), 20);
    assert_eq!(target_fps(FpsActivityInputs { focused: false, unfocused_secs: 15.0, ..Default::default() }), 8);
    assert_eq!(target_fps(FpsActivityInputs { focused: false, unfocused_secs: 130.0, ..Default::default() }), 2);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p station-3d default_quality_is_medium && cargo test -p station-app fps_governor_steps`
Expected: FAIL

- [ ] **Step 3: Implement `quality.rs` and motion-aware `fps.rs`**

Implement `QualityTier`, `EffectiveQuality::profile()`, `QualityStepdownMonitor` (`> 42 ms` EMA over `4.0 s`), runtime Bevy system updating `DirectionalLightShadowMap`, `Msaa`, and `Bloom` when `QualityTier` changes, and Win32 `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut anim, 0)` in `fps.rs`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d quality:: && cargo test -p station-app fps::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/quality.rs crates/station-3d/src/lib.rs && git commit -m "feat(3d): add QualityTier with Medium default and Auto/High/Low profiles"
git add crates/station-app/src/fps.rs crates/station-app/src/gpu.rs crates/station-app/src/main.rs && git commit -m "feat(app): add motion-aware FPS governor and Win32 reduce-motion check"
```

---

### Task 2: 7-Mip Roughness-Convolved `OfficeIbl` + Hemisphere Diffuse Irradiance

**Files:**
- Modify: `crates/station-3d/src/ibl.rs`

**Interfaces:**
- Produces: `build_ibl_cubemap(is_night: bool) -> Image` with `texture_descriptor.mip_level_count == 7` (`64 → 32 → 16 → 8 → 4 → 2 → 1` × 6 faces, `TextureFormat::Rgba16Float`) and `build_diffuse_cubemap(is_night: bool) -> Image` (`32 × 32 × 6`) encoding smooth hemisphere wrap `(0.5 * dir.y + 0.5)` (`#FFF4DC` / `#A9B98A` day; `#8FA3D9` / `#2E3654` night).

- [ ] **Step 1: Write failing test in `crates/station-3d/src/ibl.rs`**

```rust
#[test]
fn specular_ibl_has_7_convolved_mips_with_decreasing_high_frequency_contrast() {
    let img = build_ibl_cubemap(false);
    assert_eq!(img.texture_descriptor.mip_level_count, 7);
    let c_mip0 = mip_face_luminance_variance(&img, 0);
    let c_mip4 = mip_face_luminance_variance(&img, 4);
    assert!(c_mip4 < c_mip0 * 0.25, "rough mip 4 ({c_mip4}) must blur softboxes vs mip 0 ({c_mip0})");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d specular_ibl_has_7_convolved_mips`
Expected: FAIL (`mip_level_count` is `1`)

- [ ] **Step 3: Implement 7-mip GGX lobe convolution & hemisphere diffuse in `crates/station-3d/src/ibl.rs`**

For each mip `m` (`0..7`, size `64 >> m`, `roughness = m as f32 / 6.0`), widen softbox angular falloff exponent `exp = lerp(16.0, 1.15, roughness.sqrt())` and blend toward hemisphere sky/ground average as `roughness²` rises, packing all 6 faces per mip level in `wgpu` cubemap mip-major layout (`for mip in 0..7 { for face in 0..6 { ... } }`).

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p station-3d ibl::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/ibl.rs && git commit -m "fix(ibl): generate 7-mip GGX roughness pyramid and hemisphere diffuse"
```

---

### Task 3: HDR Emissives (`unlit: false`), `ROOM_LAMPS` Occupancy, Night Calibration & Weather/Nap Lighting

**Files:**
- Modify: `crates/station-3d/src/lights.rs`
- Modify: `crates/station-3d/src/street/city_grid.rs:1090-1180`
- Modify: `crates/station-3d/src/street/country_beach.rs:1160-1850`

**Interfaces:**
- Produces in `lights.rs`:
  - `RoomLampZone { pub id: &'static str, pub min_xz: Vec2, pub max_xz: Vec2, pub high_lumens: f32, pub low_lumens: f32, pub manual_off: bool }`
  - `pub fn compute_room_lamp_target(zone: &RoomLampZone, occupied: bool, is_night: bool) -> f32`
  - `pub fn compute_sun_and_exposure(is_night: bool, cloud: f32, rain: f32, lightning_flash: f32, nap_blend: f32) -> (f32, Color, f32)`.

- [ ] **Step 1: Write failing tests in `crates/station-3d/src/lights.rs`**

```rust
#[test]
fn room_lamps_brighten_when_occupied_and_weather_nap_modulate_sun_and_exposure() {
    let desks = &ROOM_LAMP_ZONES[1]; // Open Desks
    let occ_lm = compute_room_lamp_target(desks, true, true);
    let empty_lm = compute_room_lamp_target(desks, false, true);
    assert!(occ_lm > 90_000.0 && empty_lm < 20_000.0);
    let mut switched = *desks;
    switched.manual_off = true;
    assert_eq!(compute_room_lamp_target(&switched, true, true), 0.0);
    let (clear_lux, _, clear_ev) = compute_sun_and_exposure(false, 0.0, 0.0, 0.0, 0.0);
    let (storm_lux, _, _) = compute_sun_and_exposure(false, 1.0, 1.0, 0.0, 0.0);
    let (_, _, nap_ev) = compute_sun_and_exposure(false, 0.0, 0.0, 0.0, 1.0);
    assert!((storm_lux / clear_lux - 0.45).abs() < 0.02);
    assert!(nap_ev > clear_ev, "nap dims scene exposure by 16%");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d room_lamps_brighten_when_occupied`
Expected: FAIL

- [ ] **Step 3: Fix `unlit` HDR emissives, remove city `NotShadowCaster`, and implement `ROOM_LAMPS` + weather/nap lighting**

Set `unlit: false, base_color: Color::BLACK` on every HDR emissive bulb/window material in `lights.rs`, `city_grid.rs`, and `country_beach.rs`; remove `NotShadowCaster` from city buildings/roofs/shops when `quality.city_shadows == true`; set day sun to `#FFE6C7` with `shadow_normal_bias: 0.45`; add `0.25 s` occupancy sampler over `LiveSessionWorker`, `SubagentWorker`, and `OfficeStaffNpc` lerping `ROOM_LAMPS` (`dt * 6.0` up, `dt * 1.5` down); wire `lightning_flash` double-pulse + `0.6..1.4 s` delayed `SfxKind::Thunder`, cloud/rain sun attenuation, nap `16%` dim, and daytime-off terrace bollards & phone-booth bulbs.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d lights::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/lights.rs && git commit -m "feat(lights): add ROOM_LAMPS occupancy, night calibration, and weather"
git add crates/station-3d/src/street/city_grid.rs crates/station-3d/src/street/country_beach.rs && git commit -m "fix(street): enable HDR bloom emissives and restore city building shadows"
```

---

### Task 4: 3 Custom WGSL Shaders (`hover_outline`, `cup_steam`, `shop_interior`), `RoundedBox` & Mipmaps/Anisotropy

**Files:**
- Create: `crates/station-3d/src/shaders/mod.rs`
- Create: `crates/station-3d/src/shaders/hover_outline.wgsl`
- Create: `crates/station-3d/src/shaders/cup_steam.wgsl`
- Create: `crates/station-3d/src/shaders/shop_interior.wgsl`
- Modify: `crates/station-3d/src/palette.rs`, `crates/station-3d/src/backdrops.rs`, `crates/station-3d/src/interact.rs`, `crates/station-3d/src/lib.rs`

**Interfaces:**
- Produces:
  - `shaders::HoverOutlineMaterial` (`extrude: f32 = 0.042`, `color: LinearRgba = (2.6, 1.45, 0.3, 1.0)`, `CullMode::Front`), `shaders::CupSteamMaterial` (`time: f32`, `warmth: f32`, `AlphaMode::Blend`), `shaders::ShopInteriorMaterial` (`ExtendedMaterial<StandardMaterial, ShopGlowExt>` with `glow: f32`).
  - `palette::rounded_box_mesh(w: f32, h: f32, d: f32, r: f32, segs: usize) -> Mesh` + `palette::rug_mesh(w: f32, d: f32, r: f32, h: f32) -> Mesh`.
  - `backdrops::image_with_mipmaps(rgba: &[u8], w: u32, h: u32, repeat: bool, aniso: u16) -> Image`.

- [ ] **Step 1: Write failing mesh & mipmap tests in `palette.rs` and `backdrops.rs`**

```rust
#[test]
fn rounded_box_has_smooth_filleted_normals_and_mipchain_reaches_1x1() {
    let m = rounded_box_mesh(1.2, 0.08, 0.6, 0.02, 2);
    assert!(m.count_vertices() > 24, "must include corner fillet vertices");
    let img = image_with_mipmaps(&vec![200u8; 256 * 256 * 4], 256, 256, true, 8);
    assert_eq!(img.texture_descriptor.mip_level_count, 9); // 256..1
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d rounded_box_has_smooth_filleted_normals`
Expected: FAIL

- [ ] **Step 3: Implement WGSL shaders, `rounded_box_mesh`, `rug_mesh`, `image_with_mipmaps`, and `SelectionRing`/`HoverRing`**

Register `MaterialPlugin::<HoverOutlineMaterial>`, `MaterialPlugin::<CupSteamMaterial>`, and `MaterialPlugin::<ShopInteriorMaterial>` in `Office3dPlugin` using `embedded_asset!`. Spawn transient back-face outline child shells + `#FFB347` emissive boost on hovered prop/zone meshes (cleaning up on `Pointer<Out>`). Replace prop floor torus with flat `annulus_ring_mesh(0.42, 0.53, 48)` spawned strictly under **people**: pulsing cyan-green `SelectionRing` + white `0.35`-alpha `HoverRing`. Apply `rounded_box_mesh` to desk tops, monitors, cabinets, and planters, `rug_mesh` to room rugs, and `image_with_mipmaps(..., 8)` to repeating wood/tile/road/facade/furrow textures.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/palette.rs crates/station-3d/src/backdrops.rs && git commit -m "feat(3d): add filleted rounded_box_mesh, rug_mesh, and CPU mipchains"
git add crates/station-3d/src/shaders/ crates/station-3d/src/interact.rs crates/station-3d/src/lib.rs && git commit -m "feat(shaders): add hover_outline, cup_steam, and shop_interior WGSL"
```

---

### Task 5: 3-Stop Vertical Sky Gradient & Per-Backdrop/Weather `DistanceFog`

**Files:**
- Create: `crates/station-3d/src/sky.rs`
- Modify: `crates/station-3d/src/lights.rs`, `crates/station-3d/src/camera.rs`, `crates/station-3d/src/lib.rs`

**Interfaces:**
- Produces: `sky::compute_fog_settings(backdrop: BackdropKind, is_night: bool, rain: f32, is_fog_weather: bool, polar_angle: f32) -> DistanceFog` and `sky::SkyDomePlugin` rendering the 3-stop vertical sky gradient (`#6F9DCC → #B5CCE0 → #E2EAF0` day; `#060A16 → #121B36 → #2A3560` night).

- [ ] **Step 1: Write failing test in `crates/station-3d/src/sky.rs`**

```rust
#[test]
fn fog_range_tightens_in_rain_and_fog_and_matches_backdrop_palette() {
    let clear = compute_fog_settings(BackdropKind::City, false, 0.0, false, 0.9);
    let foggy = compute_fog_settings(BackdropKind::Countryside, false, 0.0, true, 0.9);
    let FogFalloff::Linear { start: s0, end: e0 } = clear.falloff else { panic!() };
    let FogFalloff::Linear { start: s1, end: e1 } = foggy.falloff else { panic!() };
    assert!((s0 - 40.0).abs() < 1.0 && (e0 - 96.0).abs() < 1.0);
    assert!((s1 - 14.0).abs() < 1.0 && (e1 - 52.0).abs() < 1.0);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d fog_range_tightens_in_rain`
Expected: FAIL

- [ ] **Step 3: Implement `sky.rs` and attach `DistanceFog` to `MainOfficeCamera` & `FirstPersonCamera`**

Spawn an inverted `NotShadowCaster` sky sphere (`r = 260.0`, vertex-colored 3-stop gradient updated on day/night blend) centered on the active 3D camera, and update `DistanceFog` every frame from `BackdropKind`, `LightingState`, `WeatherVisualState`, and camera polar tilt.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p station-3d sky::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/sky.rs crates/station-3d/src/lights.rs crates/station-3d/src/camera.rs crates/station-3d/src/lib.rs && git commit -m "feat(sky): add 3-stop sky gradient dome and dynamic DistanceFog"
```

---

### Task 6: Exact Orthographic Camera Frustum, Damping, `zoom_to_cursor` & Photo Mode Unlock

**Files:**
- Modify: `crates/station-3d/src/layout.rs:150-200`
- Modify: `crates/station-3d/src/camera.rs:150-650`

**Interfaces:**
- Produces:
  - `camera::ortho_frustum_height(layout: OfficeLayout, aspect: f32, zoom: f32) -> f32` (`s = 8.8_f32.max(12.0 / aspect.max(0.25))`, `height = 2.0 * s / (layout.base_zoom() * zoom)`)
  - `camera::zoom_target_at_cursor(target: Vec3, cursor_ground_hit: Vec3, old_zoom: f32, new_zoom: f32) -> Vec3`
  - `CameraRigState { photo_unlocked: bool, follow_worker: Option<Entity>, pan_vel: Vec2, auto_cam_idle_secs: f32 }`.

- [ ] **Step 1: Write failing camera math tests in `crates/station-3d/src/camera.rs`**

```rust
#[test]
fn ortho_height_widens_on_narrow_aspect_and_photo_unlock_clamps_on_exit() {
    let h_wide = ortho_frustum_height(OfficeLayout::Pro, 16.0 / 9.0, 1.0);
    let h_narrow = ortho_frustum_height(OfficeLayout::Pro, 0.85, 1.0);
    assert!((h_wide - 22.0).abs() < 0.05); // 2 * 8.8 / 0.8 = 22.0m
    assert!(h_narrow > 34.0, "narrow drawer viewport must expand vertical span so width fits");
    let mut rig = CameraRigState::default_for(OfficeLayout::Hq);
    assert_eq!(rig.default_offset, Vec3::new(19.0, 23.0, 19.0));
    rig.set_photo_mode(true);
    rig.polar = 0.08;
    rig.zoom = 4.8;
    rig.set_photo_mode(false);
    assert!(rig.polar >= 0.35 && rig.zoom <= 2.8);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d ortho_height_widens_on_narrow_aspect`
Expected: FAIL

- [ ] **Step 3: Implement ortho frustum math, HQ `[19,23,19]` offset, exponential glide, inertia, `zoom_to_cursor`, `keep_near`, follow, `auto_cam`, and Photo unlock**

Update `ScalingMode::FixedVertical { viewport_height }` dynamically from stage viewport aspect ratio; set `far = 320.0`; damp `target` & `zoom` with `1.0 - (-dt * 4.0).exp()`, pan velocity with `0.95_f32.powf(dt * 60.0)`, raycast ground `y = 0` under cursor on scroll wheel, clamp target within `layout.reach() + 3.0` (`hold_above_ground()`), follow selected worker when `follow_action` is enabled, orbit gently after `30 s` idle (`!reduce_motion`), and unlock full `360°` / `[0.05, 1.52]` polar / `[0.3, 6.0]` zoom in Photo Mode.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p station-3d camera::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/layout.rs crates/station-3d/src/camera.rs && git commit -m "feat(camera): match Oracle ortho frustum, glide, cursor zoom, and photo unlock"
```

---

### Task 7: First-Person Obstacles, `KeyE` Activation, Playable `TvGames` & Billiards Aim/NPC, and Projected `PlaceCard`

**Files:**
- Modify: `crates/station-3d/src/camera.rs:30-140, 1050-1520`
- Modify: `crates/station-ui/src/shell/stage_overlays.rs:1450-1650`
- Modify: `crates/station-app/src/bridge.rs:3980-4150`

**Interfaces:**
- Consumes: `station_canvas2d::tv_games::{PlayerInput, TvGamesSim::step_with_input}`.
- Produces:
  - Complete `ObstacleGrid` blocking outer perimeter walls (with doorway openings), terrace railings, phone/karaoke booths, foosball, altar, shredder, trees, and shop counters.
  - `FirstPersonActionEvent` bridged to `PropActivated`, `WorkerSelected`, sleeping-worker wake, street vendor buy, and live `PlayerInput { left, right, up, down, action_a, action_b }` into `TvGamesSim::step_with_input`.
  - 3D screen-projected `PlaceCard` (`world_to_viewport` + `±22 px` offset) with dedicated `"window"`, `"door"`, `"printer"`, and `"wc"` card builders, `.ptip` hover label, and `"door"`/`"wc"`/`"window"`/`"deploy"` (`y = 0.16`) zone chips.

- [ ] **Step 1: Write failing tests in `crates/station-3d/src/camera.rs` and `crates/station-app/src/bridge.rs`**

```rust
#[test]
fn obstacle_grid_blocks_outer_walls_and_railings_except_lobby_door() {
    let grid = ObstacleGrid::for_layout(OfficeLayout::Pro);
    // Attempt to walk straight through north/west solid wall:
    let start = Vec2::new(-7.4, 0.0);
    let end = grid.slide_move(start, Vec2::new(-9.0, 0.0), 0.28);
    assert!(end.x > -8.1, "player must not walk through outer office wall");
}

#[test]
fn place_card_builders_cover_window_door_printer_and_wc_distinctly() {
    for kind in ["window", "door", "printer", "wc"] {
        let card = build_place_card_model(kind, &Default::default());
        assert_ne!(card.kind_key, "desks", "{kind} must not fall back to generic desks card");
    }
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p station-3d obstacle_grid_blocks_outer_walls && cargo test -p station-app place_card_builders_cover_window`
Expected: FAIL

- [ ] **Step 3: Implement FP `ObstacleGrid`, `KeyE` dispatch, playable `TvGames` + Billiards 3D aim/NPC, `.ptip`, and projected `PlaceCard`**

Set FP walk speed to `2.0 m/s`, eye height `1.529 m` (`Pixar`) / `1.288 m` (`Toy`), keep camera in FP until fade-out peaks, check `forward.dot(to_target) > 0.45`, emit `PropActivated` / `WorkerSelected` / wake on `KeyE`, feed keyboard `WASD`/`Arrows` + `KeyJ`/`KeyK` into `TvGamesSim::step_with_input` while seated at the lounge sofa, spawn 3D white aim ray + ghost contact ring + NPC opponent in Billiards without overwriting mouse `fp.yaw`, and anchor `PlaceCard` to projected 3D coordinates with empty-stage click-to-close. Mark Phase 2 rows `[x]` in `PARITY_LEDGER.md`.

- [ ] **Step 4: Run tests and smoke capture check**

Run: `cargo test -p station-3d && cargo test -p station-ui && cargo test -p station-app --lib`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/camera.rs && git commit -m "fix(fp): block outer walls, wire KeyE actions, TvGames input, and cue aim"
git add crates/station-ui/src/shell/stage_overlays.rs crates/station-app/src/bridge.rs PARITY_LEDGER.md && git commit -m "feat(stage): project 3D PlaceCards, add prop tooltips, and zone chips"
```
