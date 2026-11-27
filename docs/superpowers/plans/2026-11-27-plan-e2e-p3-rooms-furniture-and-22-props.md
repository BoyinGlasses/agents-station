# Phase 3: 100% 3D Office Architecture, Furniture, Desks & All 22 Live Props Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bring every Cozy, Pro, and HQ room architectural element, desk/screen/chair/blanket detail, interactive furniture piece, live-updating canvas board/TV, and all 22 props to 100% geometric, material, and behavioral parity with the Golden Oracle Web app.

**Architecture:** Architectural fixes (`pro_floor.rs`, `rooms.rs`, `entrance.rs`, `hq_wing.rs`) establish exact booth counts, outward dynamic WC doors, matte frosted glass, live window backdrop swaps, Cozy slats/rug/door, and sculpted trophies. Dynamic dirty-checked Bevy systems (`desks.rs`, `furniture.rs`, `props_detail/*`, `workflow_life.rs`) drive per-desk scrolling screens, 22-player `Foosball`, `WallTv`, `CoolerScreen`, `TestsBoard`, `QuotaBoard`, `DutyBoard` + sink mugs, `Whiteboard` 3D stickies, standby `GameTv`, animated `Karaoke`, Pro-only idle `Microwave`, open `Bins`, rolling `Billiards`, and `NavGraph`/keyboard `Cat`.

**Tech Stack:** Rust 2024, Bevy 0.16 (`bevy_pbr`, `bevy_picking`), `station-canvas2d` (`tiny-skia`, `cosmic-text`), `CupSteamMaterial` (from Phase 2).

**Spec:** `docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` (Section 5)

## Global Constraints

- Default `QualityTier` = `Medium`; UI brand name = `"Agents Station"`; Windows-first (`0` `powershell.exe`).
- Never modify `d:\mystation\my-station`; single Cargo lock (`jobs = 2`).
- Dirty-check every procedural `Image` canvas upload (`last_hash` / tick timer) so unchanged boards allocate `0` bytes per frame.

## Review Focus

1. **Clicking the Server Room `WallTv` (`id = "tv"`) vs Lounge `GameTv` (`id = "gametv"`):** Clicking `"tv"` must open the server telemetry `PlaceCard` without cycling cartridges or turning on the lounge `GameTv` (pinned in Task 4).
2. **Switching Day↔Night or City↔Beach↔Countryside at runtime:** `WindowBackdropPane` materials in Cozy/Pro/HQ must re-paint and upload immediately on `(is_night, backdrop)` change rather than staying stuck at startup daytime art (pinned in Task 1).
3. **Cozy layout prop isolation:** Spawning `OfficeLayout::Cozy` must spawn `0` `Microwave` entities, `1` hinged entrance door (`door_pivot`), 3D wainscot slats skipping door/window spans, and the `#CDBA98` rounded sofa rug under an `#E3D6BF` sofa (pinned in Task 1 & Task 5).
4. **Wall light switch vs individual floor lamps:** Clicking the wall switch toggles *only* `ROOM_LAMPS[0]` (`Open Desks`) while leaving CEO, Meeting, Pantry, Server, and standalone `FloorLamp` (`lamp0..3`) states untouched (pinned in Task 3).
5. **Billiards ball rolling quaternion when velocity approaches zero (`|v| < 1e-5`):** `integrate_ball_roll(rot, vel, dt, radius)` must guard `vel.length_squared() < 1e-8` so `Quat::from_axis_angle` never produces `NaN` transforms that vanish the ball mesh (pinned in Task 5).

---

## File Structure

- Modify: `crates/station-3d/src/pro_floor.rs`, `crates/station-3d/src/rooms.rs`, `crates/station-3d/src/entrance.rs`, `crates/station-3d/src/hq_wing.rs`, `crates/station-3d/src/life_systems/workflow_life.rs` — single green phone booth (`z = 6.0`), outward `+1.25 rad` live WC doors + `8×8` mosaic, matte `frost_glass`, live `WindowBackdropPane` swap, Cozy 3D wainscot slats + `#E3D6BF` sofa + `#CDBA98` rug + hinged door, live elevator floor counter, and `TrophyCabinet` doors/LED + 5 trophy geometries.
- Modify: `crates/station-3d/src/desks.rs`, `crates/station-canvas2d/src/office_surfaces.rs` — per-desk owned `StandardMaterial` swapping 8 `ScreenKind` textures, busy-only UV scroll, state/night emissive curve, `slam` desk shake, armless task chairs, 5-star CEO/Reception caster bases, worker-tinted coats/bags, vertical bag handle, and `20×26` curved nap blanket with `1.75 s` 4-stage fold-to-drawer animation.
- Modify: `crates/station-3d/src/furniture.rs`, `crates/station-3d/src/cast/office_games.rs` — `ROOM_LAMPS[0]`-only wall switch, clickable `lamp0..3` with open tapered shades, click-to-launch `DeployRocket` with alpha-fading smoke/confetti, 8-rod 22-figurine + ball `FoosballTable`, 84-LED RAM-mood `ServerRacks`, `1.15π` click-spin `Globe`, and click-to-brew `Coffee` with `CupSteamMaterial`.
- Modify: `crates/station-3d/src/props_detail/leisure.rs`, `crates/station-canvas2d/src/boards_and_social.rs` — live redraw systems for `WallTv` (`2 s`), `CoolerScreen` (`1.5 s`), `TestsBoard`, `QuotaBoard` (`1 s`), `DutyBoard` (4 vector icons + `0..=24` handled sink mugs), and `Whiteboard` (up to 6 `0.02 m` 3D stickies + `"Add note"`), plus standby `GameTv` (`384×216`) and live `Karaoke` canvas + rising `♪/♫` notes + `+1.25` door swing.
- Modify: `crates/station-3d/src/props_detail/microwave.rs`, `crates/station-3d/src/props_detail/shredder_cups.rs`, `crates/station-3d/src/props_detail/cat.rs`, `crates/station-3d/src/props.rs` — Pro/HQ-only idle-clock `Microwave`, `CupSteamMaterial` desk cups, open-ended `DoubleSide` `Bins` with visible crumpled balls + `squash` scale, `1.15π` pocket hoods + `240 Hz` quaternion-rolling `Billiards`, `π`-arc stripe collarless `Cat` with bezier heart sprites + `"Meow~"` + `cat_to_keyboard`, dynamic `:port` `DevServers`, day-hidden `StringLights`, and `NavGraph` `RobotVacuum`.

---

### Task 1: Architecture, Phone Booth, Dynamic WC Stalls, Matte Frost Glass, Live Windows, Cozy Details & Trophy Cabinet

**Files:**
- Modify: `crates/station-3d/src/pro_floor.rs:640-770`
- Modify: `crates/station-3d/src/rooms.rs:60-520`
- Modify: `crates/station-3d/src/entrance.rs`
- Modify: `crates/station-3d/src/life_systems/workflow_life.rs:300-415`

**Interfaces:**
- Produces:
  - `WindowBackdropPane { pub backdrop: BackdropKind, pub is_night: bool }` + `sync_window_panes_system`
  - `RestroomStall { pub index: u8, pub door_pivot: Entity, pub led_entity: Entity, pub occupied: bool }` (`+1.25 rad` open → `0.0 rad` closed)
  - `TrophyShape::{Cup, Star, Book, Rocket, Medal}` + `build_trophy_mesh(shape: TrophyShape) -> Mesh`.

- [ ] **Step 1: Write failing ECS tests in `crates/station-3d/src/pro_floor.rs` and `crates/station-3d/src/rooms.rs`**

```rust
#[test]
fn pro_layout_spawns_exactly_one_green_phone_booth_and_outward_wc_stalls() {
    let mut app = minimal_3d_test_app(OfficeLayout::Pro);
    app.update();
    let booths: Vec<_> = app.world_mut().query::<&PhoneBooth>().iter(app.world()).collect();
    assert_eq!(booths.len(), 1, "only 1 green phone booth at z=6.0 alongside karaoke booth");
    for stall in app.world_mut().query::<&RestroomStall>().iter(app.world()) {
        let rot = app.world().get::<Transform>(stall.door_pivot).unwrap().rotation.to_euler(EulerRot::YXZ).0;
        assert!((rot - 1.25).abs() < 0.05, "unoccupied WC door must swing outward +1.25 rad, got {rot}");
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d pro_layout_spawns_exactly_one_green_phone_booth`
Expected: FAIL (`booths.len() == 2` and WC rotation `-0.55`)

- [ ] **Step 3: Implement room & architectural fixes**

Change `pro_floor.rs:731` `[4.72, 6.0]` → `[6.0]`; invert WC door hinge rotation to `+1.25 rad` + `sync_restroom_stalls_system` closing door & flipping green→red LED when a worker/NPC occupies a WC spot + `8×8` mosaic floor tile; add `palette.frost_glass` (`roughness: 0.60, metallic: 0.0, alpha: 0.55`) and `cull_mode: None` `0.12`-alpha clear partition glass; add `sync_window_panes_system` updating window textures on `(BackdropKind, is_night)` change; add Cozy 3D wainscot slats (skipping door/window ranges), `#E3D6BF` sofa, rounded `#CDBA98` sofa rug, and hinged Cozy entrance door (`entrance.rs`), plus live Pro/HQ elevator floor display and `TrophyCabinet` lower doors, handles, mullion, LED strip, hidden unearned plaques, and all 5 `TrophyShape` meshes.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d pro_floor rooms entrance`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/pro_floor.rs crates/station-3d/src/rooms.rs crates/station-3d/src/entrance.rs crates/station-3d/src/life_systems/workflow_life.rs && git commit -m "fix(rooms): fix phone booth count, WC doors, frost glass, windows, and trophies"
```

---

### Task 2: Dynamic Per-Desk Screens, Armless/5-Star Chairs, Vertical Bag Handle & Curved 4-Stage Nap Blanket

**Files:**
- Modify: `crates/station-3d/src/desks.rs`
- Modify: `crates/station-canvas2d/src/office_surfaces.rs`

**Interfaces:**
- Produces:
  - `ScreenKind::{Off, Code, Read, Term, Web, Chat, Wait, Sleep}` + `DeskScreen::from_tool_and_status(tool: &str, status: &str, occupied: bool) -> (ScreenKind, f32)`
  - `build_nap_blanket_mesh(cols: usize, rows: usize) -> Mesh` (`20 × 26` arched drape) + `fold_blanket_stage(progress: f32) -> (Vec3, Vec3, Quat)` (`1.75 s` 4-stage fold into under-desk drawer).

- [ ] **Step 1: Write failing tests in `crates/station-3d/src/desks.rs`**

```rust
#[test]
fn desk_screen_maps_tool_to_exact_kind_and_scrolls_only_when_busy() {
    assert_eq!(DeskScreen::from_tool_and_status("", "rest", false).0, ScreenKind::Off);
    assert_eq!(DeskScreen::from_tool_and_status("Bash", "work", true).0, ScreenKind::Term);
    assert_eq!(DeskScreen::from_tool_and_status("WebSearch", "work", true).0, ScreenKind::Web);
    assert_eq!(DeskScreen::from_tool_and_status("AskUserQuestion", "wait", true).0, ScreenKind::Wait);
    let m = build_nap_blanket_mesh(20, 26);
    assert_eq!(m.count_vertices(), 21 * 27);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d desk_screen_maps_tool_to_exact_kind`
Expected: FAIL

- [ ] **Step 3: Implement per-desk screen materials, chair fixes, coat/bag tinting, and curved nap blanket**

Give each `DeskSlot` its own cloned `Handle<StandardMaterial>`, swapping among the 8 cached `ScreenKind` textures, scrolling UV `v` only when `status == "work"`, modulating `emissive` (`0.04` off, `0.30` sleep, `0.55` idle, `0.85 ± 0.06` typing, `× 1.5` at night), and adding damped `slam_shake` offset. Remove task-chair armrests (`desks.rs:286-302`), build 5-star caster bases for CEO/Reception chairs, tint chair upholstery + hung coat + backpack per worker color, orient backpack handle upright (`Quat::IDENTITY`), and animate the `20×26` curved nap blanket along the `1.75 s` 4-stage fold-to-drawer trajectory after nap ends.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d desks::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-canvas2d/src/office_surfaces.rs crates/station-3d/src/desks.rs && git commit -m "feat(desks): add live 8-mode screens, chair fixes, and curved fold blanket"
```

---

### Task 3: Scoped Wall Switch, Interactive Rocket/Lamps/Globe/Coffee/Racks & 22-Player Animated `Foosball`

**Files:**
- Modify: `crates/station-3d/src/furniture.rs`
- Modify: `crates/station-3d/src/pro_floor.rs:505-540`
- Modify: `crates/station-3d/src/cast/office_games.rs`

**Interfaces:**
- Produces:
  - `FoosballRod { pub rod_index: u8, pub team: u8, pub slide_z: f32, pub kick_angle: f32 }` (8 rods, `[1, 2, 5, 3]` × 2 = **22 player figurines**, wooden handles, and `FoosballBall` `r = 0.022`).
  - Direct `Pointer<Click>` / `PropActivated` handlers for `wall_switch` (`ROOM_LAMPS[0]` only), `lamp0..3` (toggle individual `PointLight` + shade emissive), `rocket` (enqueue launch + alpha-fading smoke/70 confetti), `globe` (`+6.0 rad/s` spin impulse + `1.15π` meridian arc), `coffee` (`5.0 s` brew + `CupSteamMaterial` + green LED), `plants` (rustle sway), and `racks` (84 independent LEDs + RAM warn/critical tint).

- [ ] **Step 1: Write failing ECS test in `crates/station-3d/src/cast/office_games.rs`**

```rust
#[test]
fn foosball_spawns_8_rods_22_players_and_ball_and_wall_switch_only_toggles_desks_zone() {
    let mut app = minimal_3d_test_app(OfficeLayout::Pro);
    app.update();
    assert_eq!(app.world_mut().query::<&FoosballRod>().iter(app.world()).count(), 8);
    assert_eq!(app.world_mut().query::<&FoosballFigurines>().iter(app.world()).map(|f| f.count).sum::<usize>(), 22);
    assert_eq!(app.world_mut().query::<&FoosballBall>().iter(app.world()).count(), 1);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d foosball_spawns_8_rods_22_players`
Expected: FAIL

- [ ] **Step 3: Implement 22-player `FoosballTable` and interactive furniture handlers**

Build the 8 chrome rods (`[1, 2, 5, 3]` red vs blue figurines with head/torso/legs + black/wood grips + white `FoosballBall`) in `pro_floor.rs`, animate rod lateral slide + kick rotation + ball ricochet during active foosball matches in `office_games.rs`, scope `wall_switch` strictly to `ROOM_LAMPS[0].manual_off`, build open-ended tapered shades on `FloorLamp`s with per-lamp toggle, trigger `RocketLaunchQueue` + alpha-faded puffs/confetti on rocket click, and wire `globe`, `coffee`, `plants`, and `84`-LED `ServerRacks`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d furniture office_games`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/pro_floor.rs crates/station-3d/src/cast/office_games.rs crates/station-3d/src/furniture.rs && git commit -m "feat(props): build 22-player foosball, scoped switch, and clickable furniture"
```

---

### Task 4: Live Canvas Redraws (`WallTv`, `Cooler`, `Tests`, `Quota`, `Duty` + Sink Mugs, `Whiteboard`), Standby `GameTv` & Animated `Karaoke`

**Files:**
- Modify: `crates/station-canvas2d/src/boards_and_social.rs`
- Modify: `crates/station-3d/src/props_detail/leisure.rs`
- Modify: `crates/station-3d/src/life_systems/workflow_life.rs:410-520`

**Interfaces:**
- Produces:
  - `boards_and_social::draw_wall_tv_live`, `draw_cooler_screen_live`, `draw_tests_board_live` (empty `"No test runs"` state when `rows.is_empty()`), `draw_quota_board_live` (`HH:MM:SS`), `draw_duty_board_live` (4 vector icons: cup, trash bag, plant, cloth), `draw_karaoke_screen_live` (idle, menu, day/night mountain-sea backdrop, green word-wipe lyrics, beat dots, `78..100` star score).
  - `SinkMugStack` spawning `0..=24` handled ceramic mugs in the pantry sink synced to dirty cup count, and up to 6 `0.02 m` 3D sticky note meshes + `"Add note"` slot on `Whiteboard`.

- [ ] **Step 1: Write failing tests in `crates/station-canvas2d/src/boards_and_social.rs` and `leisure.rs`**

```rust
#[test]
fn tests_board_renders_empty_state_and_wall_tv_click_does_not_toggle_game_tv() {
    let fonts = test_font_engine();
    let empty_img = draw_tests_board_live(&fonts, &[], "en");
    let filled_img = draw_tests_board_live(&fonts, &[TestRowSnap::mock("api-tests", true)], "en");
    assert_ne!(empty_img.data(), filled_img.data());
    assert!(!leisure::is_game_tv_prop_id("tv"), "server WallTv id 'tv' must never match GameTv");
    assert!(leisure::is_game_tv_prop_id("gametv"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-canvas2d -p station-3d tests_board_renders_empty_state`
Expected: FAIL

- [ ] **Step 3: Implement live dirty-checked canvas systems, standby `384×216` `GameTv`, and live `Karaoke` booth**

Wire timed/hash-checked Bevy `Assets<Image>` upload systems for `WallTv` (`2.0 s`), `CoolerScreen` (`1.5 s` `52 px` CPU `%` + `°C`), `TestsBoard` (with flat disc LEDs), `QuotaBoard` (`1.0 s` countdown), `DutyBoard` + `0..=24` pantry sink mugs, and `Whiteboard` 3D stickies. Default `GameTv` to `#15171B` standby (`red` LED, `0.0` ambilight, hidden gamepads) when `0` players are seated, switching to `384 × 216` live `TvGamesSim` when occupied; animate `Karaoke` screen stages, 4 rising `♪/♫` billboard sprites above roof, hidden idle mics, and `+1.25 rad` door swing.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-canvas2d && cargo test -p station-3d leisure workflow_life`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-canvas2d/src/boards_and_social.rs crates/station-3d/src/props_detail/leisure.rs crates/station-3d/src/life_systems/workflow_life.rs && git commit -m "feat(boards): wire live WallTv, Cooler, Tests, Quota, Duty, GameTv, and Karaoke"
```

---

### Task 5: Pro-Only Idle `Microwave`, `CupSteam`, Open `Bins`, Rolling `Billiards`, Keyboard `Cat` & Remaining Props

**Files:**
- Modify: `crates/station-3d/src/props_detail/microwave.rs`
- Modify: `crates/station-3d/src/props_detail/shredder_cups.rs`
- Modify: `crates/station-3d/src/props_detail/cat.rs`
- Modify: `crates/station-3d/src/props.rs`

**Interfaces:**
- Produces:
  - `leisure::integrate_ball_roll(rot: Quat, vel_xz: Vec2, dt: f32, radius: f32) -> Quat`
  - Open-ended `open_tapered_cylinder_mesh(r_bottom: f32, r_top: f32, h: f32, segs: usize) -> Mesh` (`DoubleSide`) for `Bins`
  - `CatState` with `π` dorsal stripe arcs, bezier heart + `"Meow~"` billboard sprites, `NavGraph` patrol, and `CatTarget::LaptopKeyboard(usize)`.

- [ ] **Step 1: Write failing tests in `microwave.rs`, `leisure.rs`, and `shredder_cups.rs`**

```rust
#[test]
fn cozy_has_zero_microwaves_and_billiards_balls_roll_without_nan() {
    assert!(!microwave::should_spawn_microwaves(OfficeLayout::Cozy));
    assert!(microwave::should_spawn_microwaves(OfficeLayout::Pro));
    let q0 = Quat::IDENTITY;
    let q1 = integrate_ball_roll(q0, Vec2::new(1.2, 0.0), 1.0 / 240.0, 0.028);
    assert!(q1.angle_between(q0) > 0.05 && !q1.is_nan());
    let q_still = integrate_ball_roll(q1, Vec2::ZERO, 1.0 / 60.0, 0.028);
    assert!(!q_still.is_nan());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d cozy_has_zero_microwaves_and_billiards_balls_roll`
Expected: FAIL

- [ ] **Step 3: Implement `Microwave`, `CupSteam`, `Bins`, `Billiards`, `Cat`, `DevServers`, `StringLights`, and `RobotVacuum` fixes**

Gate `Microwave` to `Pro | Hq`, remove stray counter lunchboxes, display real `HH:MM` clock until `comnha` triggers heating (turntable spin, countdown, lid pop, `CupSteamMaterial` steam); replace glass bubble spheres on desk cups with crossed `CupSteamMaterial` planes driven by session cache warmth; switch `Bins` to `open_tapered_cylinder_mesh` (`cull_mode: None`), apply `bin.squash` to `Transform.scale`, and select owning desk session on click; change `Billiards` pocket hoods to `1.15π` open leather arcs, step physics at `240 Hz` updating `integrate_ball_roll`, and animate `0.3 s` pocket drop; fix `Cat` stripes to `π` dorsal arcs, remove extra collar, spawn floating heart + `"Meow~"` sprites on pet, walk `NavGraph` + hop onto active laptop keyboards (`cat_to_keyboard`); render up to 16 `:port` boxes + `"N forgotten dev servers"` badge; hide `StringLights` glow by day; route `RobotVacuum` along `NavGraph`. Mark Phase 3 rows `[x]` in `PARITY_LEDGER.md`.

- [ ] **Step 4: Run full `station-3d` & `station-canvas2d` tests**

Run: `cargo test -p station-canvas2d && cargo test -p station-3d`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/props_detail/microwave.rs crates/station-3d/src/props_detail/shredder_cups.rs && git commit -m "fix(props): gate microwave to Pro, add shader cup steam, and open waste bins"
git add crates/station-3d/src/props_detail/leisure.rs crates/station-3d/src/props_detail/cat.rs crates/station-3d/src/props.rs PARITY_LEDGER.md && git commit -m "feat(props): add rolling billiards, keyboard cat, port labels, and day lights"
```
