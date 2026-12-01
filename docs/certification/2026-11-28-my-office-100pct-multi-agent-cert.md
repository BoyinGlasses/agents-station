# Agents Station v4 — 100% `my-office` v0.6.0 + 4-Agent Native Parity Certification

- **Date:** 2026-11-28
- **Branch:** `main` (direct inline execution)
- **Golden Oracle:** `khanh020905/my-office` `v0.6.0` (commit `b682288`)
- **Desktop Brand:** `Agents Station`
- **First-Class Agents Certified:** `Claude Code`, `Codex`, `Antigravity`, `OpenCode`
- **Parity Ledger:** `587 / 587` verified `[x]` (`0` partial, `0` unported) — see [PARITY_LEDGER.md](../../PARITY_LEDGER.md)

---

## 1. Execution Scope (Plans 1 → 6)

| Plan | Focus | Key Delivered Parity | Status |
|---|---|---|---|
| **Plan 1** | RAM Guard & Multi-Agent Backend | 4-agent real adapters (`claude`, `codex`, `antigravity`, `opencode`), zero-PowerShell Win32 telemetry/process/window/service layer, atomic persistence, SSE/HTTP/OTLP parity, `tasks.rs` runner, `undo.rs`, `vault.rs`, `mac_hold.rs`, `auto_resume.rs` | Verified `[x]` |
| **Plan 2** | PBR Lighting, Shaders, Sky & Camera | Full mipmapped repeating textures (`aniso: 8`), ACES/EV100 studio exposure, day/night IBL & room lamps, sky dome & fog, `ShopInteriorMaterial`/`VelvetSheenMaterial`/`HoverOutlineMaterial`/`CupSteamMaterial`, ortho/FP camera & obstacle grid | Verified `[x]` |
| **Plan 3** | 3D Rooms, Furniture, Props & Chibi | Cozy/Pro/HQ rooms, 44-desk HQ wing, 22+ interactive props (`GameTv` `384x216`, `ArcadeCabinet` `96x72`, billiards, foosball, karaoke, rocket, shredder, microwave, cat, altar), 6 sculpted chibi hairstyles, Pixar/Toy rigs, 2-bone arm IK | Verified `[x]` |
| **Plan 4** | Backdrops, Ministop, VN Shops & Street Life | 8 VN walk-in chains incl. `Ministop` (`ministop.svg`), 10 walk-in shops, 13 regional eateries, `32x64` UV1 facades, 4-corner traffic signals, 13 vehicle specs + offstage sirens, 12 rain-gated street vignettes + live 8-step CSGT + 2026-07-01 Hanoi LEZ, shadow-free Countryside paddies & ChibiRig kites (zero material leak on unload), Beach shoreline foam/palms/boats | Verified `[x]` |
| **Plan 5** | Cast, Nav, Life Systems, Replay & Audio | 9 office staff roles (workday schedule, 18:30–20:15 Mop cleaner, altar incense), meals/breaks (`comnha`/`comtrua`/Friday teatime), office games, street outings (`ministop`/`evswap`/`pickleball`/`photobooth`/`nhau`/`payday`), fire drill muster evacuation, Hung Kings + day swaps + 13:30 nap bell, polyphonic 27-SFX WebAudio parity | Verified `[x]` |
| **Plan 6** | UI, Zalo Chat, Settings, Drawers, i18n & Cert | 5 `BeVietnamPro` weights + `JetBrainsMono-600` + `PlexThaiLooped`, collision-free `1280x720` TopBar (`en`/`vi`/`th`), Light Zalo `460px` GroupChat + 4-agent Task Sheet + Quick Commands + Prompt Coach + stickers + lightbox, `408px` 4-tab Settings + all 7 `More` controls, compact 2D Lite (`<= 52px` rows), per-session `SessionDrawer` todos, local-tz `Timeline`, `MacDrawer` Verdict Hero + 30m sparklines + 6-cat RAM bar + Stranded assign, `BurnDrawer` 2 tabs + model colors, `ReplayBar` `10..120x` + `#rp-rec`, `PhotoBar` `KeyP` flash, cream CSGT card, `/panel` Enter IDE focus + hover card, float-safe `f64` plurals + `fmt_num` + 23 Thai keys synced + localized whereabouts/photostrip | Verified `[x]` |

---

## 2. Final Low-RAM Sequential Single-Crate Test Gate

Executed strictly sequentially (`-j 1`, `--test-threads=1`, zero `--workspace` runs, verified `FreeSwap_MB >= 2,048 MB`) on final `HEAD` after pre-audit pass 1 & pass 2 fixes (`#1–#9`):

| # | Crate | Command | Result | Warnings |
|---|---|---|---|---|
| 1 | `station-core` | `cargo test -j 1 -p station-core --lib -- --test-threads=1` | **233 / 233 PASS** | 0 |
| 2 | `station-launcher` | `cargo test -j 1 -p station-launcher --lib -- --test-threads=1` | **13 / 13 PASS** | 0 |
| 3 | `station-canvas2d` | `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1` | **25 / 25 PASS** | 0 |
| 4 | `station-3d` | `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + `station_3d.exe --test-threads=1` | **179 / 179 PASS** | 0 |
| 5 | `station-ui` | `cargo test -j 1 -p station-ui --lib -- --test-threads=1` | **97 / 97 PASS** | 0 |
| 6 | `station-app` (bin) | `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1` | **76 / 76 PASS** | 0 |
| 7 | `station-app` (integration) | `cargo test -j 1 -p station-app --test capture_smoke -- --test-threads=1` | **2 / 2 PASS** (`smoke` PNG + `587/587` ledger gate) | 0 |
| **Total** | **All 6 crates** | Sequential single-crate gates | **623 / 623 unit + 2 / 2 smoke PASS** | **0** |

---

## 3. Sequential Single-Scene Visual Certification

Captured strictly **1 scene per process invocation** via `agents-station.exe --capture-scene <scene> --out artifacts/native-<scene>.png` (`1280x720`) and visually verified against `artifacts/oracle-*.png`:

| Scene | Artifact | Visual Verdict |
|---|---|---|
| Pro Day (City) | `artifacts/native-pro.png` | PASS — warm studio daylight, crisp hardwood/pantry/conference/director/lounge zones, clean 4-corner traffic & VN street |
| Pro Night (City) | `artifacts/native-pro-night.png` | PASS — navy sky, glowing street lamp pools, twinkling fairy lights, warm interior lamps, neon signs |
| Cozy Day | `artifacts/native-cozy.png` | PASS — 9-desk wood studio, bookcase/globe/racks/rocket/arcade/fish tank, zero clipping |
| HQ Day (44 Desks) | `artifacts/native-hq.png` | PASS — 4-department tinted carpets, Mixue/GS25/ATM/park/pickleball exterior, zero terrace overlap |
| Pro Countryside | `artifacts/native-pro-country.png` | PASS — shadow-free green/gold/flooded paddies, sparkling meandering river, flying egret, zero material leak on backdrop unload |
| Pro Beach | `artifacts/native-pro-beach.png` | PASS — smooth shoreline wave fade (zero perpendicular stripes), basket boats, umbrellas/loungers, coconut palms |
| Street Shops | `artifacts/native-street-shops.png` | PASS — GS25 walk-in interior, `29K` banner, bánh mì cart, VinFast VF3, Grab bike, overhead wires |
| Chibi Close-Up | `artifacts/native-chibi-closeup.png` | PASS — Pixar & Toy proportions, all 6 sculpted hair shells, layered eyes, accessories, 2-bone IK typing pose, held props |
| HUD Pro (Vietnamese) | `artifacts/native-hud-pro-vi.png` | PASS — zero TopBar overlap at `1280x720` VI, top-right white Zalo Chat Peek toast with zero permission-card collision, 4-agent SessionRail + `+` Harnesses + subagent chip, multi-select Activity filters |
| 2D Lite (Vietnamese) | `artifacts/native-lite-2d-vi.png` | PASS — 2-row header, unified top permission card, rounded grouped rows (`<= 52px`), indented subagent row, zero 3D overlays |
| Settings 4-Tab Popover | `artifacts/native-settings-4tab.png` | PASS — recaptured post pre-audit fixes: `408px` 4-tab popover (`Office \| Characters \| Display \| More`), `High` default quality tier highlighted (`In use: High`), `.q-bars` signal bars, persisted policy controls & toggles |

---

## 4. Certification Verdict

**CERTIFIED 100% PASS.** All 6 plans (`Plan 1` → `Plan 6`), pre-audit pass 1 & pass 2 fixes (`#1–#9`: idempotent `antigravity:` prefix, empty `UserPromptSubmit` guard, `run_interactive_rpc_turn` + `BgSessionWatcher` runtime wiring, Windows `sqlite3.exe` discovery, real `Private WS` telemetry, 1-point sparkline normalization, 4-agent CLI hook filter, dead-field cleanup), all `623 / 623` unit/bridge checks + `2 / 2` `capture_smoke` integration checks verified fresh across all 6 crates, all `587 / 587` parity ledger entries, and all `11 / 11` single-scene visual captures pass with zero warnings, zero regressions, zero PowerShell/wmic/ffmpeg spawns in production code, and zero GPU/CPU leaks across layout/backdrop/view-mode cycles.

---

## 5. Pre-Audit Remediation Gate (2026-12-01, Findings `#1–#18`)

All 18 pre-audit findings (`Must Fix #1–#12`, `Should Fix #13–#17`, `Nice to Have #18`) fixed cleanly and verified across all 6 crates via sequential single-crate gates (`-j 1`, `--test-threads=1`):

| # | Crate | Command | Result |
|---|---|---|---|
| 1 | `station-core` | `cargo test -j 1 -p station-core --lib -- --test-threads=1` | **247 / 247 PASS** |
| 2 | `station-launcher` | `cargo test -j 1 -p station-launcher --lib -- --test-threads=1` | **13 / 13 PASS** |
| 3 | `station-canvas2d` | `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1` | **25 / 25 PASS** |
| 4 | `station-3d` | `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + `station_3d.exe --test-threads=1` (+ `cargo check -j 1 -p station-3d --lib`) | **180 / 180 PASS** |
| 5 | `station-ui` | `cargo test -j 1 -p station-ui --lib -- --test-threads=1` | **97 / 97 PASS** |
| 6 | `station-app` (bin) | `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1` | **77 / 77 PASS** |
| **Total** | **All 6 crates** | Sequential single-crate gates (`0` failed, `0` ignored) | **639 / 639 unit PASS** |

---

## 6. Post-Audit Wave Remediation Gate (2026-12-01)

Waves 1–3 (**Tasks 1–19** + post-review fixes, commit range `0be5dae..9184e56`, 36 commits) implemented via strict TDD and verified across all 6 workspace crates + integration smoke harness (`-j 1`, `--test-threads=1`, `FreeSwap_MB = 16,845–18,596 MB`):

| # | Crate | Command | Result |
|---|---|---|---|
| 1 | `station-core` | `cargo test -j 1 -p station-core --lib -- --test-threads=1` | **280 / 280 PASS** |
| 2 | `station-launcher` | `cargo test -j 1 -p station-launcher --lib -- --test-threads=1` | **15 / 15 PASS** |
| 3 | `station-canvas2d` | `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1` | **27 / 27 PASS** |
| 4 | `station-3d` | `cargo check -j 1 -p station-3d --lib` + `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + `station_3d.exe --test-threads=1` | **189 / 189 PASS** |
| 5 | `station-ui` | `cargo test -j 1 -p station-ui --lib -- --test-threads=1` | **102 / 102 PASS** |
| 6 | `station-app` (bin) | `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1` | **87 / 87 PASS** |
| 7 | `station-app` (integration) | `cargo test -j 1 -p station-app --test capture_smoke -- --test-threads=1` | **2 / 2 PASS** (`capture_scene_smoke` + `587/587` ledger gate) |
| **Total** | **All 6 crates** | Sequential single-crate gates (`0` failed, `0` ignored) | **700 / 700 unit + 2 / 2 smoke PASS** |

---

## 7. Final Pre-Audit Closure Gate (2026-12-01)

Final pre-audit closure plan (**Tasks 1–8**, 14 re-review findings closed across commits `68ca47b..3ea3bb4`, on top of plan `99e848d`, range `e6e887a..3ea3bb4`) implemented via strict TDD and verified across all 6 workspace crates + `capture_smoke` (`-j 1`, `--test-threads=1`, `FreeSwap_MB = 20,113–20,199 MB`):

| # | Crate | Command | Result |
|---|---|---|---|
| 1 | `station-core` | `cargo test -j 1 -p station-core --lib -- --test-threads=1` | **291 / 291 PASS** |
| 2 | `station-launcher` | `cargo test -j 1 -p station-launcher --lib -- --test-threads=1` | **15 / 15 PASS** |
| 3 | `station-canvas2d` | `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1` | **28 / 28 PASS** |
| 4 | `station-3d` | `cargo check -j 1 -p station-3d --lib` + `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + `station_3d-d37c27f08a91eb60.exe --test-threads=1` | **191 / 191 PASS** |
| 5 | `station-ui` | `cargo test -j 1 -p station-ui --lib -- --test-threads=1` | **103 / 103 PASS** |
| 6 | `station-app` (bin) | `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1` | **91 / 91 PASS** |
| 7 | `station-app` (integration) | `cargo test -j 1 -p station-app --test capture_smoke -- --test-threads=1` | **2 / 2 PASS** (`capture_scene_smoke` + `587/587` ledger gate) |
| **Total** | **All 6 crates** | Sequential single-crate gates (`0` failed, `0` ignored) | **719 / 719 unit + 2 / 2 smoke PASS** |

---

## 8. v0.1.0 Re-Deep-Review Release Gate & Standalone Verification (2026-12-01)

All **11 Must-Fix findings** and **all three accompanying Should-Fix groups** are closed on top of `cfa06e8`; executable source ends at `f816cc7` after decoupling `fetch_remote_telemetry` snapshot updates and extending `/api/sys` & `/api/vault` timeouts, followed by `bda5c7a` isolating `claude_dir` in the attached refresh telemetry test. A follow-up test-only commit (`3127639`) explicitly exercises Codex `shell_command` and `apply_patch` on both permission/denied HTTP routes, including null command/path aliases, and the full core gate was rerun afterward. The changes preserve the existing architecture and add no dependencies. Independent core/app review findings were fixed and their scoped re-reviews passed.

- Permission policy now normalizes hook/RPC aliases, skips null aliases, preserves MCP/file-tool classification, checks every MultiEdit path and Codex `changes`/`fileChanges` source plus `move_path` destination, and catches Windows drive-relative sensitive paths.
- Successful PIN changes durably rotate pairing tokens and invalidate cookies, including independently loaded CLI/server stores. Token-storage errors fail closed; QR exchanges set a cookie then redirect to a clean URL.
- Relative CLI discovery paths are ignored; blocked loops cannot create undo snapshots or consume overlap warnings; malformed hook arrays return errors without writes; Antigravity upgrades/uninstalls recognize owned hooks at any port.
- Task-thread read/modify/write operations are serialized and timestamped at completion; failed registration/spawn rollback removes the matching reservation.
- Tray worker handles/PIDs clear on minimize and close, language reaches child workers, badge IPC releases the mutable controller borrow, and parent HTTP startup distinguishes started/attached/failed and exits on failure.
- MP4 creation/frame/audio/finalization errors cancel capture, release the encoder, remove partial output and report failure. Native prompts use the shared work-card/permission path with resume/account config, while steering uses the shared busy guard and chat audit. Remote action toasts follow HTTP/JSON results; successful presence/preferences remain silent.
- Quick-list writes require remote task permission; Service honors global/subcommand LAN flags; Doctor bypasses proxies; fallback hook JSON is emitted only for empty replies.

### Fresh Sequential Test Gate

Every coordinator Cargo invocation used `$env:CARGO_TARGET_DIR="D:/mystation/cargo-target"` and `-j 1`; test runners used `--test-threads=1`. No workspace Cargo command was used and the coordinator never launched overlapping Cargo commands. An externally started `cargo test --release -j 1 --locked` appeared during release optimization; the owned build was stopped and resumed only after external Cargo exited.

| # | Crate | Command | Result |
|---|---|---|---|
| 1 | `station-core` | `cargo test -j 1 -p station-core --lib -- --test-threads=1` | **335 / 335 PASS** |
| 2 | `station-launcher` | `cargo test -j 1 -p station-launcher --lib -- --test-threads=1` | **15 / 15 PASS** |
| 3 | `station-canvas2d` | `cargo test -j 1 -p station-canvas2d --lib -- --test-threads=1` | **28 / 28 PASS** |
| 4 | `station-3d` | `cargo check -j 1 -p station-3d --lib` + `cargo rustc -j 1 -p station-3d --lib --profile test -- -C codegen-units=64` + `station_3d-9f80379af7e830fb.exe --test-threads=1` | **194 / 194 PASS** |
| 5 | `station-ui` | `cargo test -j 1 -p station-ui --lib -- --test-threads=1` | **103 / 103 PASS** |
| 6 | `station-app` (bin) | `cargo test -j 1 -p station-app --bin agents-station -- --test-threads=1` | **115 / 115 PASS** |
| 7 | `station-app` (integration) | `cargo test -j 1 -p station-app --test capture_smoke -- --test-threads=1` | **2 / 2 PASS** (`capture_scene_smoke` + `587/587` parity ledger) |
| **Total** | **All 6 crates** | Final source, `0` failed, `0` ignored, `0` filtered | **790 unit + 2 smoke PASS (792 total)** |

Baseline regression runs observed **23 core failures** and **6 desktop failures** before their fixes. The additional real Codex `fileChanges`/rename bypass also failed a focused Cargo regression before remediation. All final gates above pass. An early RTK-filtered run was excluded; `rtk proxy cargo` preserved the exact requested test arguments for certification.

No `station-3d` source changed; its check, fresh constrained test build and all 194 tests were nevertheless rerun. The earlier 11-scene visual matrix remains historical; this refresh reran the requested 3D/HUD capture smoke.

### Release Build, Package & Standalone Smoke

- `cargo build -j 1 --release -p station-app --bin agents-station` -> **PASS**, `D:/mystation/cargo-target/release/agents-station.exe` (**69,924,352 bytes**).
- Staged EXE is byte-identical to the release build: `D:/mystation/release-v0.1.0/agents-station-v0.1.0-windows-x86_64/agents-station.exe`.
- PE: x64 (`0x8664`), PE32+ (`0x20B`), GUI subsystem `2`, `.rsrc` present; **33** static DLL imports, **0** static `mfplat.dll`/`mfreadwrite.dll` imports.
- ZIP: `D:/mystation/release-v0.1.0/agents-station-v0.1.0-windows-x86_64.zip` (**25,047,437 bytes**), CRC-verified; includes EXE, README, LICENSE and **44** asset files matching the repository. Runtime `data/` is excluded.
- SHA-256, also recorded in `D:/mystation/release-v0.1.0/SHA256SUMS.txt`:
  - ZIP: `5cce5f5c0a2ae95fbc26e2ae0b56b3dec53229923bc5ba6a71d5c34bf9303fd9`
  - EXE: `ebff260749266a2be18eb856759f94eb2b901d2d1c9c86d72d04ac88b76ede0a`

Standalone checks used CWD `%TEMP%`, isolated temporary `OFFICE_DATA_DIR`, and the staged release EXE:

| Check | Result |
|---|---|
| `--version` | Exit `0`, `agents-station 0.1.0` |
| `gui --help` | Exit `0`, GUI usage text |
| `doctor` | Exit `0`, doctor diagnostics |
| `--capture-scene smoke --out <temp>/release-smoke.png` | Exit `0`, valid **1280x720** PNG, **588,510 bytes**, **921,600 / 921,600** non-black pixels |
| Isolated EXE without assets, `--capture-scene timelapse-mp4` | Exit `1`, clear required-assets error, no MP4 created |

### Concern Commits

Each code commit includes regression coverage. The following commits precede this certification update:

| Commit | Concern |
|---|---|
| `c7d3d39` | docs(plan): scope re-deep-review fixes and release verification |
| `07e6141` | fix(core): close hook and Codex approval danger bypasses |
| `1f6a448` | fix(core): revoke pairing credentials on PIN changes |
| `1a73d85` | fix(core): ignore relative CLI search directories |
| `de1f97e` | fix(core): reject blocked tools before undo snapshots |
| `4fa5190` | fix(core): reject malformed hook arrays without panicking |
| `aad0044` | fix(core): migrate Antigravity hooks across ports |
| `3192723` | fix(core): serialize task threads and target spawn rollback |
| `d6c4d4e` | fix(core): require remote task permission for quick writes |
| `bb29620` | fix(core): emit fallback JSON only for empty hook replies |
| `3879ae3` | fix(app): clear hidden workers and forward tray language |
| `22a7a57` | fix(app): exit tray parent on HTTP startup failure |
| `4289060` | fix(app): cancel and clean up failed MP4 captures |
| `cc0e3b4` | fix(app): honor global LAN and bypass doctor proxies |
| `5076cfd` | fix(app): align prompt steering and remote action results |
| `3127639` | test(core): cover Codex hook approval aliases |
| `7ed5bb9` | docs(cert): certify re-deep-review fixes and refreshed v0.1.0 |
| `f816cc7` | fix(app): decouple attached telemetry updates and extend sys timeout |
| `bda5c7a` | test(app): isolate claude_dir in attached refresh telemetry test |

**Release verdict:** requested fixes, automated gates, release build and standalone checks **PASS**. Local work is ready for `git push` and `git tag v0.1.0`; neither operation was performed as part of this refresh.
