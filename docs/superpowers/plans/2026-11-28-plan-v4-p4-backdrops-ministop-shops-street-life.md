# Plan 4: 100% Backdrops, Restored `Ministop` & 8 VN Walk-In Shops, Traffic & 12 Street Vignettes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (STRICTLY SEQUENTIAL — NEVER concurrent `cargo` or GPU captures). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Achieve 1:1 parity with `khanh020905/my-office` (`v0.6.0`) across City/Countryside/Beach backdrops, restore the deleted **`Ministop`** chain + all 8 bespoke VN walk-in shop interiors & counter decals, fix distant painted fronts, traffic density/signals/ambulance/Grab decals, and make all 12 street vignettes + CSGT checkpoint schedule-accurate, rain-aware, and animated.

**Architecture:** Separate untinted window/frame faces from wall colors in `street/mod.rs` & `city_grid.rs`, restore `lampAt`/`avoid` utility-pole culling and open-shop-only night pools, add `NotShadowCaster` to Countryside dikes & rice tufts, restore `ministop.svg` + `Ministop` (`softserve`/`fryer`/mother+child) and 3D counter/sign decals across `shops_walkin.rs`, paint real 2D interior scenes for distant fronts in `vn_shop_brands.rs`, wire `busyAt(h)`/`walkersAt(h)`/`StreetClockOverride`/rain checks into `traffic.rs` & `scenes_{a,b}.rs`, and hook CSGT stops onto real lane violators.

**Tech Stack:** Rust 2024, Bevy 0.16, `station-canvas2d` (`tiny-skia`, `resvg`), `public/assets/brands/ministop.svg`.

**Spec:** `docs/superpowers/specs/2026-11-28-my-office-100pct-multi-agent-spec.md` (§1–§3)

## Global Constraints

- **Ultra-Low-RAM Rule:** `.cargo/config.toml` `jobs = 1`, `codegen-units = 4`. Test ONLY 1 crate at a time (`station-canvas2d` or `station-3d`) with `-j 1 -- --test-threads=1`.
- **Golden Visual Reference:** `khanh020905/my-office` (`src/office/world/backdrops/*.js`, `public/assets/brands/ministop.svg`).
- **Ultra-Atomic Commits:** 1 concern per Conventional Commit (`<= 72 chars`).

## Review Focus

1. **Rain & Hour Gating Across Street Vignettes & Shops:** When `WeatherVisualState::raining == true` or at `03:00` AM, outdoor Pickleball, Badminton, *Đá cầu*, *Cờ tướng*, *Quán nhậu*, Morning *Xôi*, Mixue dancer, and Ministop mother+child MUST hide/pack up rather than standing in rain or at 3 AM (pinned in Task 5).
2. **Distant Painted Chain Fronts vs Raw UV Atlas:** `draw_painted_chain_front` MUST paint an actual storefront window scene rather than blitting the raw unplaced UV decal sheet (`menu + QR + counter panel` side by side) onto distant buildings (pinned in Task 3).
3. **Emergency Vehicles & Multi-Crossing Red Lights:** Ambulance (`#D62828` kit stripes intact, not painted white) & Firetruck MUST stay offstage except periodic `25–45 min` siren runs (`SfxKind::Siren`), and regular lane vehicles MUST stop at EVERY signalized crossing along their street (not just 1 hardcoded `stop_cross`) and wrap beyond camera frustum (pinned in Task 4).
4. **Countryside Shadow Banding & Beach Overcrowding:** Countryside paddy dikes & 26 rice clumps MUST carry `NotShadowCaster` (zero black grid outline), and Beach palm placement MUST match Oracle's 70-sample acceptance (~35 palms, no 4 invented terrace umbrellas) (pinned in Task 2).
5. **City Utility Poles & Night Light Pools:** Utility poles MUST skip `lampAt` and `avoid` zones so cables break across intersections instead of ringing the office balcony, and warm shopfront night pools MUST appear ONLY on open walk-in shops (`shops.js:555, 822`) (pinned in Task 1).

---

## File Structure

- Add asset: `assets/brands/ministop.svg` (copied from `khanh020905/my-office/public/assets/brands/ministop.svg`) + update `scripts/sync-assets.mjs` & `crates/station-canvas2d/src/brands.rs`.
- Modify: `crates/station-3d/src/street/mod.rs`, `crates/station-3d/src/street/city_grid.rs`, `crates/station-canvas2d/src/street_surfaces.rs` — untinted window frames/glass on `push_facade_box`, RNG alignment (`32×64` night atlas), `lampAt` + `avoid` pole culling, 4-corner traffic poles, PBR `#A9ADB3`/`#C9CDD2` lanes, open-shop-only night pools, sun-shadowed approach shade trees, `SpotFinder` camera-occlusion scoring.
- Modify: `crates/station-3d/src/street/country_beach.rs` — `NotShadowCaster` on dikes & rice tufts, remove invented `"LÀNG YÊN BÌNH"` plaque, `ChibiRig` kite kids, ~35 Beach palms, remove 4 invented flanking umbrellas, smooth hemisphere *thuyền thúng*, flattened `0.55` boat hulls, bright unlit day lighthouse lamp.
- Modify: `crates/station-3d/src/street/shops_walkin.rs`, `crates/station-3d/src/street/eat_com.rs`, `crates/station-canvas2d/src/vn_shop_brands.rs` — restore `Ministop` (`ministop.svg`, `softserve`, `fryer`, `KEM TƯƠI 10K / GÀ RÁN 25K`, mother+child), spawn all `rects.panel` & `rects.extra` 3D counter/blade/A-frame/cushion decals, replace raw UV atlas blit on distant fronts with 2D storefront paintings, fix convenience store till side (`x = +2.2`) + stocked drink fridges + GS25 parasol table, schedule Mixue `snowDancer` + `SfxKind::Mixue`, fix Cộng sign wall + outdoor stools, articulate ĐMX dancer hours, schedule `Quán cơm` Mon–Sat + waiter + Friday *bún đậu* smoke + `comtrua` seats.
- Modify: `crates/station-3d/src/street/traffic.rs` — `#D62828` ambulance kit paint, full `cars.json` palette, offstage siren dispatch + `SfxKind::Siren`, multi-crossing red+amber stops, beyond-frustum wrap, `busyAt(h)`/`walkersAt(h)` density curve, kerb parking + blinkers + overtaking, rotated Grab/XanhSM back/helmet decals, dry-daytime floral Ninja Lead, raycasted shade stops, stainless `"BÁNH MÌ"` cart + `"TRÀ ĐÁ"` stall, sidewalk+zebra pedestrian graph stopping leg swing at red lights.
- Modify: `crates/station-3d/src/street/scenes_a.rs`, `crates/station-3d/src/street/scenes_b.rs`, `crates/station-3d/src/backdrops.rs` — insert live `StreetClockOverride`, wire rain gating into `VignetteSchedule`, animate & schedule all 12 vignettes (ATM payday queue + `beep`, EV locker + battery sync + `2026-07-01` LEZ, Photo studio hours + curtain flash + `shutter`, Pickleball hours + live CI rallies + `pock`, real CSGT patrol/pull-over + `whistle()` + Decree 168 *Biên bản*, Xe ôm nap/wave, Barber + missing `fixer` mechanic, Morning *xôi* steam + scooter buyers, Lunar 2 bins + paper feeder + Ho Ngoc Duc calendar, Park bench sitters + animated *dưỡng sinh*/*cờ tướng* 44 moves, *Quán nhậu* grill/waiter/hotpot/catenary/`clink()`, Wedding pitched gable + `囍` + `VF8` + feast).

---

### Task 1: Fix City Facade Tinting, RNG Stream, Utility Pole Culling (`lampAt`/`avoid`), 4-Corner Signals & Open-Shop Night Pools

**Files:**
- Modify: `crates/station-3d/src/street/mod.rs:205-260, 635-715`
- Modify: `crates/station-3d/src/street/city_grid.rs:290-320, 545-660, 730-1250`
- Modify: `crates/station-canvas2d/src/street_surfaces.rs:380-590, 620-645`

**Interfaces:**
- Produces:
  - `StreetMeshBuilder::push_facade_box` painting untinted cream frames (`#E9E2D6`) + sky-blue glass (`#B2C9DA -> #3E5569`) separate from subtle wall-color tinting; `32×64` night window atlas.
  - `spawn_street_wires` enforcing `lamp_at` and `avoid` exclusion radii from `SpotFinder.taken`.
  - `CityNightShopPool` spawned ONLY on open walk-in shops (`alpha = 0.34`, hidden when shutter closes); PBR `#A9ADB3`/`#C9CDD2` lanes (no unlit glowing white at night); 4-corner traffic signal poles.

- [ ] **Step 1: Write failing tests in `city_grid.rs` and `street_surfaces.rs`**
  - `street::city_grid::tests::utility_poles_skip_lamp_and_avoid_positions`
  - `street::city_grid::tests::night_shop_pools_only_spawn_on_walkin_shops_and_hide_when_closed`
  - `street::city_grid::tests::road_lanes_are_pbr_not_unlit_and_intersections_have_4_signals`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "utility_poles_skip|night_shop_pools_only|road_lanes_are_pbr" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement City facade, RNG, wire culling, 4-corner signals, shade trees, PBR lanes, and shop pool fixes**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "street::city_grid::" -- --test-threads=1` -> PASS.

---

### Task 2: Fix Countryside Shadow-Free Dikes/Rice, Gate & Kite Kids + Beach Palm Density & Boats

**Files:**
- Modify: `crates/station-3d/src/street/country_beach.rs:370-390, 730-750, 1065-1255, 1475-1495, 1695-1745, 1935-2205`

**Interfaces:**
- Produces:
  - Countryside: `NotShadowCaster` on dikes & 26 rice clumps, clean *cổng làng* without `"LÀNG YÊN BÌNH"`, `ChibiRig` kite kids.
  - Beach: 70-iteration acceptance (~35 palms), no 4 extra flanking umbrellas, hemispherical *thuyền thúng*, `0.55` Y-flattened boat hulls, unlit day lighthouse lamp.

- [ ] **Step 1: Write failing tests in `country_beach.rs`**
  - `street::country_beach::tests::countryside_dikes_and_rice_do_not_cast_shadows`
  - `street::country_beach::tests::beach_places_oracle_palm_count_without_extra_terrace_umbrellas`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "countryside_dikes_and_rice|beach_places_oracle_palm" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement Countryside & Beach modeling fixes**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "street::country_beach::" -- --test-threads=1` -> PASS.

---

### Task 3: Restore `Ministop`, All 8 VN Walk-In Shop 3D Decals/Interiors, 2D Painted Fronts & Scheduled `Quán Cơm`

**Files:**
- Create: `assets/brands/ministop.svg`
- Modify: `crates/station-canvas2d/src/brands.rs`, `crates/station-canvas2d/src/vn_shop_brands.rs`
- Modify: `crates/station-3d/src/street/shops_walkin.rs:625-1505`
- Modify: `crates/station-3d/src/street/eat_com.rs:1-395`

**Interfaces:**
- Produces:
  - `BrandRegistry` loading `ministop.svg`; `Ministop` walk-in shop with `#003894/#FFD200/#E60012` fascia, `softserve`, `fryer` chicken warmer, posters, menu, and dry `14:00–20:00` mother+child soft-serve cone scene.
  - `shops_walkin.rs` spawning every `rects.panel` and `rects.extra` 3D decal (counter logos, Highlands/Katinat round badges, Phúc Long A-frame, Mixue round blade sign, Cộng lightbox/cushions/photos, Long Châu louvres, TGDĐ/ĐMX price tags), convenience store till at `x = +2.2` + stocked glass fridges + GS25 parasol table, weekend-evening dry Mixue `snowDancer` + `SfxKind::Mixue`, Cộng front-door sign + sidewalk stools, scheduled articulated ĐMX mascot, sliding-door `SfxKind::Ding`.
  - `draw_painted_chain_front` painting clean 2D storefront interiors (zero raw UV atlas blits).
  - `eat_com.rs` opening Mon–Sat `10:30–13:30` & `16:30–19:30` with walking waiter, dynamic diners, Friday *bún đậu* smoke, and `comtrua` seat reservation API.

- [ ] **Step 1: Write failing tests in `brands.rs`, `vn_shop_brands.rs`, `shops_walkin.rs`, and `eat_com.rs`**
  - `brands::tests::loads_ministop_svg_and_brand_pack`
  - `street::shops_walkin::tests::spawns_ministop_and_counter_panel_extra_decals`
  - `street::eat_com::tests::quans_closed_on_sunday_and_late_night`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-canvas2d --lib loads_ministop -- --test-threads=1` and `cargo test -j 1 -p station-3d --lib "spawns_ministop|quans_closed_on_sunday" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Add `ministop.svg`, implement 2D painted fronts, all 3D shop decals/interiors, and scheduled `eat_com.rs`**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-canvas2d --lib "brands::|vn_shop_brands::" -- --test-threads=1` then `cargo test -j 1 -p station-3d --lib "shops_walkin::|eat_com::" -- --test-threads=1` -> PASS.

---

### Task 4: Fix Traffic Physics, Ambulance Paint/Sirens, Rush-Hour Density, Grab/Ninja Decals & Pedestrian Graph

**Files:**
- Modify: `crates/station-3d/src/street/traffic.rs:55-190, 400-1890`

**Interfaces:**
- Produces:
  - Ambulance keeping `#D62828` kit stripes, offstage siren vehicles dispatching every `25–45 min` with `SfxKind::Siren`.
  - Multi-crossing red+amber traffic signal stops (`Vec<f32>` crossings per lane) and beyond-frustum wrap (`±62 m`).
  - `busy_at(hour)` & `walkers_at(hour)` density scaling; kerbside parking + blinkers + overtaking; Grab/XanhSM back decal rotated `-FRAC_PI_2` at `z = 0`; dry-daytime floral Ninja Lead; real sun-shadow shade check; stainless `"BÁNH MÌ"` cart + `"TRÀ ĐÁ"` stall; pedestrian leg-swing freeze while stopped at red lights.

- [ ] **Step 1: Write failing tests in `traffic.rs`**
  - `street::traffic::tests::ambulance_stays_offstage_between_siren_runs_and_keeps_red_paint`
  - `street::traffic::tests::vehicles_stop_at_multiple_red_crossings_and_scale_with_hour`
  - `street::traffic::tests::grab_back_decal_faces_rider_back_and_waiting_pedestrians_stop_legs`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "ambulance_stays_offstage|vehicles_stop_at_multiple|grab_back_decal" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement traffic, rider decal, stall, and pedestrian fixes**
- [ ] **Step 4: Run tests to verify pass & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "street::traffic::" -- --test-threads=1` -> PASS.

---

### Task 5: Wire `StreetClockOverride` + Rain Gating & Complete All 12 Street Vignettes + Real CSGT Enforcement

**Files:**
- Modify: `crates/station-3d/src/backdrops.rs` (insert & sync `StreetClockOverride` from `CastClock` / `ReplayState`)
- Modify: `crates/station-3d/src/street/scenes_a.rs:150-630`
- Modify: `crates/station-3d/src/street/scenes_b.rs:30-1160`

**Interfaces:**
- Produces:
  - `VignetteSchedule::is_active(hour, weekday, lunar_day, raining)` hiding rain-sensitive outdoor scenes during rain and honoring `StreetClockOverride`.
  - Animated, scheduled ATM, EV Swap (host battery + hinged door + `2026-07-01` LEZ), Photo Studio (curtain flash + hours), Pickleball (hours + CI rally hook + `pock`), Xe ôm (nap/wave), Barber + `fixer` mechanic, Morning *xôi* (steam + buyers), Lunar (2 bins + paper feeder + Ho Ngoc Duc lunar calendar), Park (bench sitters + animated *dưỡng sinh* + 44-move *cờ tướng*), *Quán nhậu* (grill smoke + waiter + hotpot + 15-bulb catenary + `clink()`), Wedding (pitched gable + `囍` + `VF8` + feast).
  - Real CSGT checkpoint: scheduled shifts, rain pack-up, pulls over live violators (`helmet`/`three`/`phone`/`red`/`alc` + *nhậu* leavers), plays pea-whistle `SfxKind::Whistle`, exposes full 8-step state + Decree 168 *Biên bản* fields to UI.

- [ ] **Step 1: Write failing tests in `scenes_a.rs` and `scenes_b.rs`**
  - `street::scenes_b::tests::rain_hides_outdoor_park_nhau_pickle_and_csgt_shifts`
  - `street::scenes_b::tests::csgt_pulls_over_violator_and_advances_8_step_ticket_state`
  - `street::scenes_a::tests::ev_lez_sign_requires_hanoi_and_2026_07_01`
- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -j 1 -p station-3d --lib "rain_hides_outdoor|csgt_pulls_over|ev_lez_sign_requires" -- --test-threads=1`
  Expected: FAIL.
- [ ] **Step 3: Implement `StreetClockOverride`, rain/schedule gating, and all 12 animated vignettes + CSGT**
- [ ] **Step 4: Run `station-3d` tests sequentially & commit atomically**
  Run: `cargo test -j 1 -p station-3d --lib "street::scenes_a::|street::scenes_b::|backdrops::" -- --test-threads=1` -> PASS.
  Run RAM pre-flight check, then single-scene visual spot-check ONLY for `pro-country`, `pro-beach`, `street-shops`, `pro-night`.
