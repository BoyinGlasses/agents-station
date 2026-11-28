# Plan 3: 100% 3D Rooms, Furniture, 22 Interactive Props, Chibi Rig & Portrait Studio Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (STRICTLY SEQUENTIAL — NEVER concurrent `cargo` or GPU captures). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate every 3D geometry, winding, dynamic GPU texture, prop, mini-game, chibi rig, and offscreen portrait discrepancy between `khanh020905/my-office` (`v0.6.0`) and `station-3d` / `station-canvas2d`.

**Architecture:** Fix two root-cause engine primitives in `WorldPalette` (`open_tapered_cylinder_mesh` CCW outward winding and `update_material_surface` in-place `MAIN_WORLD | RENDER_WORLD` + `AssetEvent::Modified` refresh), add missing architectural props (`areaRug`, HR `tabsMesh`, `NotShadowCaster` on Aquarium/Karaoke/glass), upgrade `WallTv`/`GameTv`/`Billiards`/`Whiteboard`, fix `ChibiRig` poses (`Idle` vs `Sleep`), coats, `Capsule` arms, `RoundedBox` backpack/outfits, `chicken`/`phone` props, and calibrate `PortraitStudio` Layer 3.

**Tech Stack:** Rust 2024, Bevy 0.16 (`bevy_pbr`, `bevy_asset`), `tiny-skia` / `cosmic-text` (`station-canvas2d`).

**Spec:** `docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md` (§1–§3)

## Global Constraints

- **Ultra-Low-RAM Rule:** `.cargo/config.toml` `jobs = 1`, `codegen-units = 4`. Run ONLY `cargo check -j 1 -p station-3d --lib` during edits and `cargo test -j 1 -p <station-canvas2d|station-3d> --lib <filter> -- --test-threads=1` for verification.
- **Golden Visual Reference:** `khanh020905/my-office` (`world/*`, `world/pro/*`, `world/furniture/*`, `world/props/*`, `people/chibi-rig.js`, `ui/portraits.js`, `ui/chat-avatars.js`).
- **Ultra-Atomic Commits:** 1 concern per Conventional Commit (`<= 72 chars`).

## Review Focus

1. **Dynamic Canvas Refresh Blackout on Tick 1 (`TestsBoard`, `Karaoke`, `Microwave`, `Cooler`, `WallTv`):** Calling `WorldPalette::update_material_surface` on any existing `Handle<StandardMaterial>` MUST mutate pixel bytes in-place (`MAIN_WORLD | RENDER_WORLD`) AND touch `materials.get_mut(mat_handle)` so Bevy re-syncs the GPU bind group instead of rendering a black quad (pinned in Task 1).
2. **Cozy Rug Overlap & Team Carpet Layering:** `areaRug` team carpets (`y = 0.012`) MUST sit strictly above Cozy's central rug (`y = 0.007`), and Cozy sofa rug (`y = 0.013`) MUST NOT share `y = 0.014` with the boss rug (`y = 0.004`) to eliminate z-fighting (pinned in Task 2).
3. **Double-Spawned Arrival Coat Z-Fighting:** When an arriving worker spawns with `has_outerwear = true`, `spawn_chibi` MUST NOT simultaneously spawn the static non-toggleable `has_coat` mesh on top of `OuterwearRig` (pinned in Task 5).
4. **Resting Workers Erroneously Sleeping Midday:** `anim_for_status("rest" | "idle")` MUST return `WorkerAnim::Idle` (upright, open eyes, no mug, no `"z"` sprites) rather than `WorkerAnim::Sleep` (pinned in Task 5).
5. **Racing Podium & Fighting Timeout Winner:** Completing 3 laps in `SAIGON RUSH` MUST transition to `FINISH` -> `RESULTS` 3-car podium (not wrap modulo 3 forever), and timeout in `ROOFTOP FIGHT` MUST award the round to the higher-HP fighter (pinned in Task 4).

---

## File Structure

- Modify: `crates/station-3d/src/palette.rs:163-190, 440-455, 600-645, 1350-1390` — outward winding on `open_tapered_cylinder_mesh`, in-place `MAIN_WORLD | RENDER_WORLD` + `materials.get_mut` in `update_material_surface`, single-sided `glass_front` helper, world-space corner-radius `rug_mesh`.
- Modify: `crates/station-3d/src/rooms.rs`, `crates/station-3d/src/desks.rs`, `crates/station-3d/src/pro_floor.rs`, `crates/station-3d/src/hq_wing.rs`, `crates/station-3d/src/furniture.rs`, `crates/station-canvas2d/src/office_surfaces.rs`, `crates/station-canvas2d/src/boards_and_social.rs` — Cozy/Pro dynamic `areaRug` team carpets, HR `tabsMesh` divider clips, non-z-fighting flat-color Cozy rugs, `8×8` terrace tile grid, `3.06 m` `#5F6E80` pod dividers, open matte desk lamp cones, bookcase interior plants, `0.575×0.812` executive chair back, `draw_cooler_screen_live` (`20.5 + cpu*6.5`), transparent-bg neon sign, whiteboard grey done stickies + dynamic dashed `"Add note"` slot + sticky tilt/pop.
- Modify: `crates/station-3d/src/props.rs`, `crates/station-3d/src/props_detail/leisure.rs`, `crates/station-3d/src/props_detail/microwave.rs`, `crates/station-3d/src/life_systems/workflow_life.rs`, `crates/station-canvas2d/src/tv_games.rs` — Aquarium `NotShadowCaster` + single-sided `metallic: 0.0` water + faceted rocks, Karaoke `NotShadowCaster` roof + un-reversed shelf mics + upright half-arch headphones + remove invented pink bar + alpha QR, `TestsBoard` all seated rows + `#2E343D` idle LEDs, `WallTv` baseline typography + real prompts/cmds/30m pulse + `rbox` bezel + night boost, `GameTv` un-reversed controllers + `384×216` + glass sheen + Racing countdown/podium + Fighting rounds/fireballs/timeout, Billiards rounded rug + 3-part leather/brass pockets, String lights `0.32 m` wire-free bulbs + Halloween palette.
- Modify: `crates/station-3d/src/chibi.rs`, `crates/station-3d/src/chibi_meshes.rs`, `crates/station-3d/src/chibi_props.rs`, `crates/station-3d/src/people.rs`, `crates/station-3d/src/portraits.rs` — fix `"rest"|"idle" -> WorkerAnim::Idle`, deduplicate arrival coat, `Capsule` upper/lower arms, `RoundedBox` backpack & 10 outfit trims, remove extra backpack flap, restore `hold('chicken')` & `hold('phone')`, billboarded animated food steam, `160×40` hair default, low-poly shadow `standIns`, `PortraitStudio` transparent duo background + foot shadow discs + Layer-3 `OfficeIbl`/hemisphere + `Box3` auto-fit + 2-stop vertical gradient headshots.

---

### Task 1: Fix `open_tapered_cylinder_mesh` Winding & `WorldPalette::update_material_surface` GPU BindGroup Refresh

**Files:**
- Modify: `crates/station-3d/src/palette.rs:555-645, 1353-1388`
- Modify: `crates/station-3d/src/life_systems/workflow_life.rs:945-980, 1500-1555`
- Modify: `crates/station-3d/src/props_detail/leisure.rs:1770-1855, 2360-2415`
- Modify: `crates/station-3d/src/props_detail/microwave.rs:865-885`
- Modify: `crates/station-3d/src/furniture.rs:1370-1390`

**Interfaces:**
- Produces:
  - `open_tapered_cylinder_mesh`: CCW outward indices `[b0, t0, b1, b1, t0, t1]` so `(v1 - v0) × (v2 - v0)` has positive dot product with vertex outward normal.
  - `WorldPalette::update_material_surface(mat_handle, materials: &mut Assets<StandardMaterial>, images: &mut Assets<Image>, surface) -> bool`: updates `MAIN_WORLD | RENDER_WORLD` `Image` pixels in-place and touches `materials.get_mut(mat_handle)`.
  - `TestsBoard` displaying all seated sessions (`LiveSessionWorker` + `PreviewCastWorker`) with `#2E343D` idle lamps.

- [ ] **Step 1: Write failing tests in `palette.rs` and `workflow_life.rs`**
  - `palette::tests::open_tapered_cylinder_triangles_wind_outward_matching_normals`
  - `palette::tests::update_material_surface_mutates_image_in_place_and_marks_material_modified`
  - `workflow_life::tests::tests_board_renders_all_seated_sessions_and_idle_lamps`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "triangles_wind_outward|marks_material_modified|tests_board_renders_all_seated" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Fix winding indices (`[b0, t0, b1, b1, t0, t1]`), upgrade `update_material_surface` signature across callers, and populate `TestsBoard` from seated workers**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "palette::|tests_board_renders_all_seated" -- --test-threads=1` -> PASS.

---

### Task 2: Rooms, Dynamic `areaRug` Team Carpets, HR `tabsMesh`, Terrace `8×8` Tiles, Pod Dividers & Furniture Polish

**Files:**
- Modify: `crates/station-3d/src/rooms.rs:460-495, 710-735, 915-945`
- Modify: `crates/station-3d/src/desks.rs:1170-1190, 1220-1240, 1360-1380, 1420-1455`
- Modify: `crates/station-3d/src/pro_floor.rs:270-290, 460-475, 655-670, 845-860`
- Modify: `crates/station-3d/src/hq_wing.rs:195-210`
- Modify: `crates/station-3d/src/furniture.rs:305-320, 425-560, 760-780, 980-1005, 1368-1390`
- Modify: `crates/station-canvas2d/src/office_surfaces.rs:150-185, 965-995, 1060-1085`
- Modify: `crates/station-canvas2d/src/boards_and_social.rs:125-150`

**Interfaces:**
- Produces:
  - `TeamAreaRug` component & update system rendering `128×128` bordered project carpets (`y = 0.012`) under Cozy desk rows and Pro half-pods (`net/live.js:79-100`).
  - `PodNameTab` (`tabsMesh`, `0.26 × 0.065 m` at `y = 1.255`) clipped onto pod divider rails (`hr.js:118-175`).
  - Exact world-space `rug_mesh(w, d, 0.35, 0.025)` without speckle darkening; Cozy rug heights (`0.004` boss, `0.007` center, `0.012` team, `0.013` sofa); `8×8` terrace tile texture; `3.06 m` `#5F6E80` pod dividers; open matte desk lamps; bookcase shelf plants; `0.575×0.812` executive backrest; hue-contrasted nap blankets; transparent-bg neon; whiteboard done-sticky `#E6E2D6` & dynamic dashed `"Add note"`.

- [ ] **Step 1: Write failing tests**
  - `rooms::tests::cozy_rugs_have_distinct_y_layers_and_terrace_uses_8x8_tiles`
  - `desks::tests::pod_divider_matches_306cm_width_and_spawns_team_area_rugs_and_tabs`
  - `boards_and_social::tests::whiteboard_draws_dashed_add_slot_at_next_free_index`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "cozy_rugs_have_distinct|pod_divider_matches_306cm" -- --test-threads=1` and `cargo test -j 1 -p station-canvas2d --lib whiteboard_draws_dashed -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement room, rug, terrace, pod divider, furniture, cooler, neon, and whiteboard fixes**
- [ ] **Step 4: Run tests to verify pass & commit atomically per file**
  Run: `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1` then `cargo test -j 1 -p station-3d --lib "rooms::|desks::|furniture::|pro_floor::" -- --test-threads=1` -> PASS.

---

### Task 3: Fix Aquarium, Karaoke Booth, Billiards, String Lights, Microwave & Wall TV

**Files:**
- Modify: `crates/station-3d/src/props.rs:465-655, 725-790`
- Modify: `crates/station-3d/src/props_detail/leisure.rs:225-385, 755-990, 1155-1620, 1770-1855, 2310-2415`
- Modify: `crates/station-3d/src/props_detail/microwave.rs:140-265`
- Modify: `crates/station-canvas2d/src/office_surfaces.rs:235-315`

**Interfaces:**
- Produces:
  - Aquarium: `NotShadowCaster` on lid/frame/water/glass, single-sided `metallic: 0.0` cyan water (`#4FC3F7`, `alpha = 0.30`), `metallic: 0.10` glass, faceted `Dodecahedron` rocks, non-emissive fish.
  - Karaoke: `NotShadowCaster` roof, single-sided glass, shelf mics visible when idle (hidden while singing), upright half-arch headphones, alpha-blended QR badge, remove invented pink lyric box.
  - Wall TV: baseline-aligned typography matching `tv.js:17-58`, real `{prompts} prompts · {cmds} cmds`, real 30-min bucketed pulse bars & live plan %, `rbox` bezel, night `1.25x` boost.
  - Billiards: rounded `rug_mesh` (`#7A2E2A`) and 3-part pocket jaws (leather cap + vertical skirt + brass rim).
  - String lights: wire-free `0.32 m` spacing + Halloween palette.

- [ ] **Step 1: Write failing tests**
  - `props::tests::aquarium_lid_and_glass_do_not_cast_shadows`
  - `props_detail::leisure::tests::karaoke_roof_has_not_shadow_caster_and_mics_visible_when_idle`
  - `office_surfaces::tests::wall_tv_renders_prompts_cmds_and_real_30m_pulse`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "aquarium_lid_and_glass|karaoke_roof_has_not" -- --test-threads=1` and `cargo test -j 1 -p station-canvas2d --lib wall_tv_renders_prompts -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement Aquarium, Karaoke, Wall TV, Billiards, String Lights, Arcade (`96×72`, `rbox`), and Microwave (`rbox`) fixes**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-canvas2d --lib wall_tv -- --test-threads=1` then `cargo test -j 1 -p station-3d --lib "props::|leisure::|microwave::" -- --test-threads=1` -> PASS.

---

### Task 4: Fix `GameTv` Controllers, `384×216` Resolution & `SAIGON RUSH` / `ROOFTOP FIGHT` Full Rules

**Files:**
- Modify: `crates/station-canvas2d/src/tv_games.rs:1-30, 1525-1960, 2125-2750`
- Modify: `crates/station-3d/src/props_detail/leisure.rs:480-525, 685-705, 1875-1895`

**Interfaces:**
- Produces:
  - `TV_W = 384, TV_H = 216`, `GameTv` controllers visible when idle (`!playing`) & hidden while players hold them, `0.05`-alpha screen glass sheen plane.
  - `SAIGON RUSH`: `3..2..1..GO!` countdown phase, `FINISH` overlay, 3-car `RESULTS` podium after 3 laps.
  - `ROOFTOP FIGHT`: `ROUND 1 / 2 / FINAL ROUND` `1.9 s` intro banner, mid-air fireball-vs-fireball collision explosion, low-HP `< 25` flashing bar, timeout winner by higher HP, `PERFECT` / `{NAME} WINS` / `DRAW GAME` end screen.

- [ ] **Step 1: Write failing tests in `tv_games.rs` and `leisure.rs`**
  - `tv_games::tests::saigon_rush_runs_countdown_and_reaches_results_podium_after_3_laps`
  - `tv_games::tests::rooftop_fight_collides_fireballs_and_awards_timeout_to_higher_hp`
  - `props_detail::leisure::tests::game_tv_controllers_visible_when_idle_hidden_when_playing`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-canvas2d --lib "saigon_rush_runs_countdown|rooftop_fight_collides" -- --test-threads=1` and `cargo test -j 1 -p station-3d --lib game_tv_controllers_visible -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement `384×216` resolution, controller visibility fix, glass sheen, and full Racing & Fighting state machines**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-canvas2d --lib tv_games:: -- --test-threads=1` then `cargo test -j 1 -p station-3d --lib game_tv_controllers_visible -- --test-threads=1` -> PASS.

---

### Task 5: Fix `ChibiRig` Idle Pose, Double Coat, `Capsule`/`RoundedBox` Geometry, `chicken`/`phone` Props & `PortraitStudio`

**Files:**
- Modify: `crates/station-3d/src/people.rs:255-355, 760-780`
- Modify: `crates/station-3d/src/chibi.rs:340-400, 610-785, 1180-1195, 1455-1975`
- Modify: `crates/station-3d/src/chibi_meshes.rs:220-255`
- Modify: `crates/station-3d/src/chibi_props.rs:285-310, 625-650` (add `PropKind::Chicken` & `PropKind::Phone` + animated billboard steam)
- Modify: `crates/station-3d/src/portraits.rs:15-395`

**Interfaces:**
- Produces:
  - `anim_for_status("rest" | "idle") == WorkerAnim::Idle` (no daytime sleep, no perpetual mug!).
  - Single `OuterwearRig` coat on arrival (zero duplicate static `has_coat` overlap).
  - `Capsule` upper/lower arms, `RoundedBox` backpack + 10 outfit trims, removed invented backpack flap, `PropKind::Chicken` (Ministop drumstick box) & `PropKind::Phone` (lit filming phone), typing IK `z = 0.48/0.42`, low-poly `standIns` shadow casters, `160×40` hair default at `High`.
  - `PortraitStudio`: transparent `alpha = 0.0` duo cards + `0.3 m` ground shadow discs + Layer-3 `OfficeIbl`/hemisphere + `Box3` auto-fit; `96×96` chat headshots with saturated 2-stop vertical gradients (`chat-avatars.js:12`).

- [ ] **Step 1: Write failing tests in `people.rs`, `chibi.rs`, `chibi_props.rs`, and `portraits.rs`**
  - `people::tests::resting_and_idle_sessions_sit_idle_not_sleeping_and_spawn_single_coat`
  - `chibi::tests::arms_use_capsules_and_props_include_ministop_chicken_and_phone`
  - `portraits::tests::duo_cards_clear_transparent_and_headshots_use_vertical_gradients`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "resting_and_idle_sessions|arms_use_capsules|duo_cards_clear_transparent" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement `ChibiRig`, `people.rs`, `chibi_props.rs`, and `PortraitStudio` fixes**
- [ ] **Step 4: Run `station-3d` tests sequentially & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "chibi|portraits::|resting_and_idle_sessions" -- --test-threads=1` -> PASS.
  Run RAM pre-flight check, then single-scene visual spot-check ONLY for `cozy`, `pro`, `chibi-closeup`.
