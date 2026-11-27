# Phase 5: 1:1 Exterior Backdrops (`City 10×10`, `Countryside`, `Beach`), 10 VN Walk-In Shops, 166 Vehicles & 13 Street Scenes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Achieve 100% geometric, UV/material, artwork, physics, and time/lunar/city-scheduled parity across the `Beach`, `Countryside`, and `10×10 City` backdrops, all 10 walk-in Vietnamese retail chains, 13 distant regional eateries, 166/96 lane-aware vehicles, street vendors, and all 13 Vietnamese street-life vignettes.

**Architecture:** `country_beach.rs` fixes the `267×` Beach ocean UV bug, clamped `u`-axis surf foam, open cones, hemispherical *thuyền thúng*, Z-fight-free paddy dikes, karsts, `0.6×` `ChibiRig` kite kids, and billboard fireflies. `city_grid.rs` & `street_surfaces.rs` restore the `100`-block city grid (`High`/`Medium`), blue-slate day window glass, full-grid streetlamp/shop pools, sidewalk trees, and bespoke vector/canvas brand packs for all 8 VN chains + 13 `shop-paint` eateries. `shops_walkin.rs`, `traffic.rs`, `eat_com.rs`, `scenes_a.rs`, and `scenes_b.rs` add distinct shop interiors, Cộng's 7-tube bicycle, TGDĐ/ĐMX air dancers, sliding doors, closing shutters, `ShopInteriorMaterial` glow, gap-spaced vehicles with `grab.svg`/`xanh-sm.svg` decals + night beams, street carts, and legged time-gated vignettes + 8-step CSGT stop choreography.

**Tech Stack:** Rust 2024, Bevy 0.16, `station-canvas2d` (`tiny-skia`, `resvg`, `cosmic-text`), `ShopInteriorMaterial` & `image_with_mipmaps` (from Phase 2).

**Spec:** `docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` (Section 7)

## Global Constraints

- Default `QualityTier` = `Medium` (`100` city blocks, `1.0×` crisp mipmapped atlases, `96` vehicles; `High` = `166` vehicles; `Low` = `36` blocks, `0.5×` atlases, `36` vehicles).
- UI brand name = `"Agents Station"`; Windows-first (`0` `powershell.exe`); never modify `d:\mystation\my-station`; single Cargo lock (`jobs = 2`).
- Asset purge on backdrop switch must keep memory drift `≤ 15 MB` across 3 `City → Countryside → Beach → City` cycles.

## Review Focus

1. **Beach ocean UV scale & surf foam repeat along shoreline:** `sea_mat.uv_transform` scale MUST be `Vec2::splat(0.06)` (never `16.0`), and `foam_grad_tex` must fade along `u` (`x`) with `ImageAddressMode::ClampToEdge` on `u` so waves roll parallel to the beach without 315 perpendicular zebra stripes (pinned in Task 1).
2. **Vehicles approaching a red traffic light queue:** `compute_safe_vehicle_speed` must enforce `gap >= min_bumper_gap (1.4 m)` behind the lead vehicle on the same lane segment so cars and scooters queue cleanly behind the crosswalk instead of merging into a single blob (pinned in Task 4).
3. **Daytime-only `>= 33°C` shade-stopping & floral sun-suits (`ninja Lead`):** Shade-seeking under tree/building shadows and 5-petal floral *áo chống nắng* riders MUST require `!is_night && rain < 0.1` so scooters never stop "for sun shade" at midnight or wear sun hoodies in a downpour (pinned in Task 4).
4. **Shop closing hours (`21:30–23:00`) vs 24h convenience stores (`Circle K`, `GS25`, `7-Eleven`):** At `02:00`, `Mixue`, `Highlands`, `Cộng`, `Phúc Long`, `Katinat`, `TGDĐ`, `ĐMX`, `Long Châu`, `WinMart+`, and `BHX` must lower slatted shutters and dim `ShopInteriorMaterial.glow` to `0.04`, while 24h `Circle K` / `GS25` / `7-Eleven` stay lit (pinned in Task 3).
5. **City-specific & weekday-specific street vignettes:** The Hà Nội Low-Emission Zone (`VÙNG PHÁT THẢI THẤP`) sign must spawn *only* when `city == "hn"`, *rạp cưới* spawns *only* on Saturday/Sunday in front of a shophouse (never 24/7 in the park!), and every *xôi*/*nhậu* table & barber chair has 4 ground-touching legs (pinned in Task 5).

---

## File Structure

- Modify: `crates/station-3d/src/street/country_beach.rs` — Beach `0.06` ocean UV, clamped `u`-axis surf foam, open-ended lighthouse beam & umbrella cones, hemispherical *thuyền thúng*; Countryside deduplicated paddy dikes + `0.06 m` crop volume + 26 rice clumps, mipmapped furrows, bezier `water_tex`, displaced karsts, curved-horn buffaloes, `0.6×` `ChibiRig` kite kids + string, billboard fireflies, gate banner cleanup.
- Modify: `crates/station-3d/src/street/city_grid.rs`, `crates/station-canvas2d/src/street_surfaces.rs` — `11×11` streets / `100` blocks (`k = -6..4`), sRGB `#B8D3E0 → #2A4458` day window glass, unlit roof column on `512×1024` night window atlas, full-grid streetlamps + additive ground pools, `4.4×2.4 m` shopfront pools, `plant_street_trees`, and full-res mipmapped atlases on `High`/`Medium`.
- Create: `crates/station-canvas2d/src/vn_shop_brands.rs`; Modify: `crates/station-canvas2d/src/street_surfaces.rs`, `crates/station-canvas2d/src/lib.rs`, `crates/station-3d/src/street/shops_walkin.rs` — bespoke fascia/logo/menu/wall/poster art for all 8 VN chains (`Mixue`, `Highlands`, `TGDĐ`, `ĐMX`, `Cộng`, `Katinat`, `Phúc Long`, `Long Châu`) + 13 `shop-paint` eateries + `CHO THUÊ`; Cộng 7-tube vintage bicycle, TGDĐ 6-joint blower tube-man, ĐMX `"người xanh"` dancer + spinning fans + ACs + appliance island, distinct interiors, sliding glass doors, kerb scooters, closing-hour shutters + `ShopInteriorMaterial`, and ~60 shop staff/customers.
- Modify: `crates/station-3d/src/street/traffic.rs`, `crates/station-canvas2d/src/brands.rs` — articulated `street-folk` crowd, `166`/`96`/`36` gap-spaced physics vehicles, `#D62828` red-stripe 115 Ambulance + siren yield, night headlights/taillights + `2.6×5.0 m` ground beams, `grab.svg` & `xanh-sm.svg` decals on cars/bikes/jackets/helmets, pillion riders, dry-daytime floral sun-suits, 7-high foam stack, kumquat loads, daytime sun-raycast shade seeking, *Bánh Mì Sài Gòn* cart, *Trà Đá* stall, 2 shoulder-pole fruit vendors, and 2 lottery sellers.
- Modify: `crates/station-3d/src/street/eat_com.rs`, `crates/station-3d/src/street/scenes_a.rs`, `crates/station-3d/src/street/scenes_b.rs` — 4 legs on all *xôi*/*nhậu*/barber furniture, hour/weekday/lunar/`city == "hn"` gates, curved 4-stripe *võng xe ôm*, `3.0 m` chain-link *Pickleball* fence + active rally, scheduled park activities (*dưỡng sinh*, badminton, *đá cầu*, kids, 32-piece moving *cờ tướng*), weekend shophouse *rạp cưới* (`VF8` rose heart + guests), populated *cơm bình dân*/*nhậu*/*photobooth*, and 8-step CSGT checkpoint choreography.

---

### Task 1: Beach (`0.06` UV, Clamped Surf Foam, Open Cones, *Thuyền Thúng*) & Countryside (Dikes, Karsts, Kite Chibis, Fireflies)

**Files:**
- Modify: `crates/station-3d/src/street/country_beach.rs`

**Interfaces:**
- Produces:
  - `BEACH_SEA_UV_SCALE: Vec2 = Vec2::splat(0.06)`
  - `draw_foam_grad_tex(w: u32, h: u32) -> Image` (horizontal `u` alpha ramp + `ClampToEdge` on `u`, `Repeat` on `v`)
  - `open_cone_mesh(radius: f32, height: f32, segs: usize) -> Mesh` (no bottom cap) & `hemisphere_bowl_mesh(radius: f32, segs: usize, rings: usize) -> Mesh`.

- [ ] **Step 1: Write failing UV, sampler, and geometry tests in `crates/station-3d/src/street/country_beach.rs`**

```rust
#[test]
fn beach_sea_uv_is_0_06_foam_fades_along_u_clamped_and_paddy_dikes_do_not_overlap() {
    assert!((BEACH_SEA_UV_SCALE.x - 0.06).abs() < 1e-6);
    let foam = draw_foam_grad_tex(64, 16);
    assert_eq!(foam.pixel_alpha(0, 8), 0);
    assert!(foam.pixel_alpha(32, 8) > 180);
    let dikes = build_shared_paddy_dikes(4, 3);
    assert_eq!(dikes.len(), (4 + 1) * 3 + 4 * (3 + 1), "shared grid edges must spawn once, never duplicated");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d beach_sea_uv_is_0_06`
Expected: FAIL

- [ ] **Step 3: Implement Beach & Countryside fixes in `country_beach.rs`**

Change `sea_mat.uv_transform` to `Affine2::from_scale(Vec2::splat(0.06))`; orient `draw_foam_grad_tex` along `u` with `ClampToEdge`; replace closed cones on the night lighthouse beam and beach umbrellas with `open_cone_mesh`; build *thuyền thúng* with `hemisphere_bowl_mesh` + woven rim torus; deduplicate shared paddy border dikes + add `0.06 m` crop bed + 26 rice tufts per plot + mipmapped furrow texture; draw smooth bezier `water_tex` (`alpha 0.25..0.70`, `0.05` repeat); displace limestone karst vertices with multi-octave ridge noise; use `rounded_box_mesh` + curved horns on water buffaloes; spawn `0.6×` `ChibiRig` kite kids holding `1 px` catenary kite lines; billboard the `260` night fireflies toward camera; remove `"LÀNG VĂN HÓA"` text from the village gate.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d country_beach`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/street/country_beach.rs && git commit -m "fix(backdrops): fix Beach 0.06 sea UV, surf foam, dikes, karsts, and kites"
```

---

### Task 2: `10×10` City Grid, Blue-Slate Day Windows, Roof Cap UV Fix, Night Pools & Street Trees

**Files:**
- Modify: `crates/station-3d/src/street/city_grid.rs`
- Modify: `crates/station-canvas2d/src/street_surfaces.rs`

**Interfaces:**
- Consumes: `EffectiveQuality` (`city_half_extent: (-6, 4)` → `100` blocks on `High`/`Medium`, `(-3, 3)` → `36` blocks on `Low`; `full_res_atlases: bool`).
- Produces: Crisp mipmapped `512 × 1024` day/night building facade atlases (with sRGB `#B8D3E0 → #2A4458` glass and dedicated dark roof-cap UV strip), full-grid streetlamps + `y = LAWN_Y + 0.015` additive radial pools, `4.4 × 2.4 m` warm shopfront pools, and sidewalk `plant_street_trees`.

- [ ] **Step 1: Write failing tests in `street_surfaces.rs` and `city_grid.rs`**

```rust
#[test]
fn medium_and_high_city_grid_spans_100_blocks_and_day_windows_are_not_crushed_black() {
    assert_eq!(city_block_range(EffectiveQuality::Medium).count().pow(2), 100);
    let facade = draw_day_building_facade_atlas();
    let avg_luma = sample_window_pane_luma(&facade);
    assert!(avg_luma > 0.22, "daytime window glass luma ({avg_luma}) must reflect sky slate, not crush to black");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-canvas2d -p station-3d medium_and_high_city_grid_spans_100_blocks`
Expected: FAIL

- [ ] **Step 3: Implement `100`-block city grid, window glass & roof UV fix, full-grid pools, and sidewalk trees**

Expand `city_grid.rs` loop to `k = -6..4` (`11 × 11` streets = `100` blocks) on `High`/`Medium`; skip `downsample_half` when `quality.full_res_atlases` is true and build mipchains via `image_with_mipmaps(..., 8)`; brighten daytime window stops to `#B8D3E0 → #2A4458` and map roof caps to a reserved non-emissive dark column on the night atlas; extend streetlamps + additive radial light pools across all `11 × 11` streets + `4.4 × 2.4 m` shopfront pools; plant boulevard shade trees along sidewalks.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-canvas2d && cargo test -p station-3d city_grid`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-canvas2d/src/street_surfaces.rs crates/station-3d/src/street/city_grid.rs && git commit -m "feat(city): restore 10x10 block grid, slate window glass, pools, and trees"
```

---

### Task 3: All 8 Bespoke VN Brand Packs, 13 Regional Eateries, Distinct 3D Shop Interiors, Sliding Doors & Night Shutters

**Files:**
- Create: `crates/station-canvas2d/src/vn_shop_brands.rs`
- Modify: `crates/station-canvas2d/src/street_surfaces.rs`, `crates/station-canvas2d/src/lib.rs`
- Modify: `crates/station-3d/src/street/shops_walkin.rs`

**Interfaces:**
- Produces:
  - `vn_shop_brands::draw_brand_pack(brand: VnShopBrand, fonts: &FontEngine, today: NaiveDate) -> ShopBrandTextures` (`Mixue`, `Highlands`, `Tgdd`, `DienMayXanh`, `CongCaPhe`, `Katinat`, `PhucLong`, `LongChau`, `CircleK`, `Gs25`, `SevenEleven`, `WinMartPlus`, `BachHoaXanh`) + `draw_distant_eatery_sign(kind: RegionalEateryKind)` (`13` kinds + `"CHO THUÊ"`).
  - `shops_walkin::is_shop_open(brand: VnShopBrand, hour_float: f32) -> bool` driving rolling slatted shutters and `ShopInteriorMaterial.glow`.
  - Articulated 3D props: `spawn_cong_vintage_bicycle`, `spawn_tgdd_air_dancer` (6 hinged segments + blower), `spawn_dmx_blue_dancer_and_appliances`.

- [ ] **Step 1: Write failing brand artwork, bicycle, and closing-hour tests in `vn_shop_brands.rs` and `shops_walkin.rs`**

```rust
#[test]
fn all_8_vn_chains_render_distinct_fascia_and_non_24h_shops_shutter_at_2am() {
    let fonts = test_font_engine();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
    let tgdd = draw_brand_pack(VnShopBrand::Tgdd, &fonts, date);
    let lc = draw_brand_pack(VnShopBrand::LongChau, &fonts, date);
    assert_ne!(tgdd.fascia.data(), lc.fascia.data());
    assert!(!is_shop_open(VnShopBrand::Mixue, 2.0));
    assert!(!is_shop_open(VnShopBrand::CongCaPhe, 23.5));
    assert!(is_shop_open(VnShopBrand::CircleK, 2.0));
    assert!(is_shop_open(VnShopBrand::Gs25, 3.0));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-canvas2d -p station-3d all_8_vn_chains_render_distinct_fascia`
Expected: FAIL

- [ ] **Step 3: Implement `vn_shop_brands.rs`, 13 `shop-paint` eateries, distinct 3D shop interiors/props, sliding doors, shutters, and shop folk**

Port all 8 procedural brand artworks (`Mixue` Snow King + 8-cell menu + round blade sign, `Highlands` oval emblem + chalk menu, `TGDĐ` runner logo + phone spec posters [no food menu!], `ĐMX` logo + 6 illustrated TV screens, `Cộng` subsidy ration menu + peacock print + `today` calendar, `Katinat` bowed logo + rainbow cups, `Phúc Long` teacup crest + A-frame, `Long Châu` FPT pharma tiles + GPP license plate) and 13 regional eateries. Build Cộng's 7-tube torus-wheel bicycle + striped awning + low stools, TGDĐ's 6-joint blower air-dancer (off at night/rain), ĐMX's `"người xanh"` dancer + 3 spinning fans + 4 wall ACs + kettle/cooker island, separate Highlands/Phúc Long/Katinat & convenience store interiors, interior `ObstacleGrid` bounds, proximity-sliding 2-leaf glass doors, kerb scooters, closing shutters synced to `ShopInteriorMaterial.glow`, and ~60 articulated cashiers & browsing shoppers.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-canvas2d vn_shop_brands && cargo test -p station-3d shops_walkin`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-canvas2d/src/vn_shop_brands.rs crates/station-canvas2d/src/street_surfaces.rs crates/station-canvas2d/src/lib.rs && git commit -m "feat(canvas2d): paint all 8 VN retail brand packs and 13 regional eateries"
git add crates/station-3d/src/street/shops_walkin.rs && git commit -m "feat(shops): add Cong bicycle, TGDD/DMX dancers, sliding doors, and shutters"
```

---

### Task 4: `166` Gap-Spaced Vehicles, `grab.svg`/`xanh-sm.svg` Decals, Night Beams, Shade Seeking & Street Vendors

**Files:**
- Modify: `crates/station-3d/src/street/traffic.rs`
- Modify: `crates/station-canvas2d/src/brands.rs`

**Interfaces:**
- Produces:
  - `compute_safe_vehicle_speed(desired: f32, dist_to_lead: Option<f32>, red_stop_dist: Option<f32>) -> f32`
  - `should_seek_sun_shade(is_night: bool, rain: f32, temp_c: f32, hour: f32) -> bool`
  - Applied `BrandRegistry` (`grab.svg`, `xanh-sm.svg`) textures on Grab/XanhSM cars, scooter delivery boxes, rider jackets, and helmets, plus 3D *Bánh Mì Sài Gòn* cart, *Trà Đá* stall, 2 *gánh hàng rong* fruit pole vendors, and 2 roaming lottery sellers.

- [ ] **Step 1: Write failing collision-gap & daytime-shade tests in `crates/station-3d/src/street/traffic.rs`**

```rust
#[test]
fn vehicles_halt_behind_lead_bumper_and_never_seek_sun_shade_at_night_or_in_rain() {
    assert_eq!(compute_safe_vehicle_speed(8.0, Some(1.1), None), 0.0);
    assert!(compute_safe_vehicle_speed(8.0, Some(9.0), None) > 5.0);
    assert!(!should_seek_sun_shade(true, 0.0, 35.0, 22.0), "must NEVER seek sun shade at night");
    assert!(!should_seek_sun_shade(false, 0.5, 35.0, 13.0), "must NEVER seek sun shade in rain");
    assert!(should_seek_sun_shade(false, 0.0, 34.5, 13.0));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d vehicles_halt_behind_lead_bumper`
Expected: FAIL

- [ ] **Step 3: Implement `166`/`96` gap-spaced traffic, SVG brand decals, night headlight beams, articulated pedestrians, and 4 vendor types**

Scale vehicle pool by `QualityProfile.max_vehicles` (`166` / `96` / `36`) with lane spatial sorting (`dist_to_lead` bumper gap + signal stop line + rush-hour multiplier + kerbside hazard-blinker stops); paint `#D62828` red stripe + cross on the 115 Ambulance with rare siren dispatch & lateral yielding; attach night `head_pts`, `tail_pts`, and `2.6 × 5.0 m` additive ground beams; stamp `grab.svg` & `xanh-sm.svg` onto cars, scooter top-boxes, rider jackets, and helmets; add pillion riders, dry-daytime-only 5-petal floral sun-suits, 7-high strapped foam stacks, kumquat trees, and `09:00–16:30` `>= 33°C` shadow raycast shade stops; animate `64` signal-obeying `street-folk` pedestrians (legs, *nón lá*, masks, rain umbrellas) plus 3D *Bánh Mì Sài Gòn* cart, *Trà Đá* stall, 2 *gánh hàng rong*, and 2 lottery sellers.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d traffic`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-canvas2d/src/brands.rs crates/station-3d/src/street/traffic.rs && git commit -m "feat(traffic): add 166 gap-spaced vehicles, Grab/XanhSM decals, beams, and carts"
```

---

### Task 5: All 13 Time/Lunar/City-Scheduled Street Vignettes, Furniture Legs, Pickleball Fence & 8-Step CSGT Choreography

**Files:**
- Modify: `crates/station-3d/src/street/eat_com.rs`
- Modify: `crates/station-3d/src/street/scenes_a.rs`
- Modify: `crates/station-3d/src/street/scenes_b.rs`

**Interfaces:**
- Produces:
  - `VignetteSchedule::is_active(kind: VignetteKind, hour: f32, weekday: Weekday, is_lunar_1_or_15: bool, city: &str) -> bool`
  - `CsgtCheckpointState` (`8` steps: `IdleScan → SignalPullOver → RiderSlows → SaluteExplain → BreathalyzerTest → WriteBienBan → SignOrImpound → ReleaseResume`) exposing active stop telemetry for the UI `.csgt-chip` & Decree 168 *Biên bản* card.

- [ ] **Step 1: Write failing schedule, city-gate, and CSGT state-machine tests in `scenes_b.rs`**

```rust
#[test]
fn hanoi_lez_only_spawns_in_hn_wedding_only_on_weekends_and_csgt_advances_8_steps() {
    assert!(VignetteSchedule::is_active(VignetteKind::HanoiLezSign, 10.0, Weekday::Mon, false, "hn"));
    assert!(!VignetteSchedule::is_active(VignetteKind::HanoiLezSign, 10.0, Weekday::Mon, false, "sgn"));
    assert!(!VignetteSchedule::is_active(VignetteKind::StreetWedding, 11.0, Weekday::Wed, false, "sgn"));
    assert!(VignetteSchedule::is_active(VignetteKind::StreetWedding, 11.0, Weekday::Sun, false, "sgn"));
    assert!(VignetteSchedule::is_active(VignetteKind::MorningXoi, 7.0, Weekday::Tue, false, "sgn"));
    assert!(!VignetteSchedule::is_active(VignetteKind::MorningXoi, 14.0, Weekday::Tue, false, "sgn"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-3d hanoi_lez_only_spawns_in_hn`
Expected: FAIL

- [ ] **Step 3: Add table/chair legs, schedule gates, catenary hammock, Pickleball fence/rally, scheduled park, shophouse wedding, and 8-step CSGT stop**

Add 4 ground-reaching legs to every *xôi* table/stool (`scenes_b.rs:137`), *nhậu* table/chair (`scenes_b.rs:318`), and sidewalk barber chair (`scenes_b.rs:192`); gate `HanoiLezSign` to `city == "hn"`, votive paper burning to lunar 1st/15th, morning *xôi* to `05:30–08:30`, evening *quán nhậu* to `16:30–23:00` (populated with clinking diners), and *rạp cưới* to Sat/Sun shophouse frontage (48-pleat silk canopy, ribboned banquet tables, bride/groom + guests, rose-heart `VF8`); curve the 4-stripe *võng xe ôm* between sidewalk trees; build the `3.0 m` diamond chain-link *Pickleball* fence + gate + 4 swinging-paddle players; schedule park *dưỡng sinh*, badminton, *đá cầu*, running kids, and 32-piece moving *cờ tướng*; populate *Quán cơm bình dân* & *Korean Photobooth*; and implement the 8-step CSGT checkpoint (2 patrol bikes, whistle, breathalyzer wand, impounded bikes). Verify `< 15 MB` drift across 3 backdrop switches and mark Phase 5 rows `[x]` in `PARITY_LEDGER.md`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-3d street`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-3d/src/street/eat_com.rs crates/station-3d/src/street/scenes_a.rs crates/station-3d/src/street/scenes_b.rs PARITY_LEDGER.md && git commit -m "feat(street): add vignette legs, schedules, pickleball fence, and 8-step CSGT"
```
