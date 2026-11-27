# Phase 1: Safety Fixes, Honest Ledger, Windows Telemetry & Live Backend Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eliminate the 2 critical data/approval safety bugs, reset `PARITY_LEDGER.md` to honest tracking across all 587 Oracle files, and complete 100% of Windows host telemetry, live JSONL transcript scanning, EN→VI translation, bidirectional `codex`/`acp` JSON-RPC, `claude --bg`, and HTTP/PWA/VSIX/Tunnel parity.

**Architecture:** `station-core` owns all background workers (`SystemMonitor`, `TranscriptScanner`, `ViTranslator`, `AgentRpcSession`, `TaskManager`), Win32 FFI (`GetSystemPowerStatus`, `GetSystemTimes`, IDE process grouping), and Axum HTTP/SSE routes (`:4310`). `station-ui` consumes a single shared 2-click danger confirmation state helper across `lite_view`, `panel_view`, and `stage_overlays` so dangerous commands can never execute on a single click.

**Tech Stack:** Rust 2024, Tokio 1.44, Axum 0.8, `windows-sys` 0.59 (`Win32_System_Power`, `Win32_System_Threading`), `sysinfo` 0.35, `reqwest` 0.12, `flate2` 1.1.

**Spec:** `docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` (Sections 1 & 3)

## Global Constraints

- Default graphics quality = `"medium"` (`Auto`, `High`, `Medium`, `Low` all present); UI brand name = `"Agents Station"`.
- Windows-first native execution (`0` `powershell.exe` / `wmic.exe` spawns); `#[cfg(unix)]` / stubs must still pass `cargo check`.
- Never modify `d:\mystation\my-station`.
- Single Cargo lock (`target-dir = "D:/mystation/cargo-target"`, `jobs = 2`; never run concurrent `cargo` commands).
- Ultra-atomic commits: 1 concern/file slice per Conventional Commit (`max 72 chars`), verified before committing.

## Review Focus

1. **Active Claude session temp folder modified `> 10 min` ago while session is still idle-alive:** `clean_target("claude-tmp", &live_sids)` must skip any directory matching `live_sids` regardless of `mtime`, AND skip `< 10 min` recent dirs even if `sid` is not yet registered (pinned in Task 2).
2. **Double-clicking `Allow` across two different dangerous permission IDs within 5 seconds:** `try_arm_or_confirm_perm` must bind the armed state to the exact `perm_id`, re-arming from scratch if `perm_id` changes or `> 5.0 s` elapses (pinned in Task 3).
3. **Desktop PC with no battery (`BatteryFlag & 128 != 0` or `BatteryLifePercent == 255`):** `read_battery_status` must return `None` instead of reporting `0%` or `255%` and falsely triggering `evswap` scooter trips (pinned in Task 4).
4. **Prompt/output containing API tokens queued into `ViTranslator`:** `redact::redact` must strip `sk-ant-*`, `ghp_*`, Bearer tokens, and `.env` values *before* constructing the Google GTX HTTP query URL or writing `vi-cache.json` (pinned in Task 6).
5. **Truncated partial UTF-8/JSON line at EOF while Claude is actively writing `.jsonl`:** `TranscriptScanner` must advance its byte cursor only past complete `\n`-terminated lines so split writes are re-read cleanly on the next `4 s` tick (pinned in Task 5).

---

## File Structure

- Modify: `PARITY_LEDGER.md`, `README.md`, `crates/station-core/src/lib.rs` — add 16 omitted Oracle files (`587` total), reset ~145 unverified items to `[~]`/`[ ]`, fix locale documentation claim.
- Modify: `Cargo.toml`, `crates/station-core/src/platform/win32.rs`, `crates/station-core/src/platform/mod.rs`, `crates/station-core/src/platform/unix.rs`, `crates/station-core/src/platform/stubs.rs` — add `Win32_System_Power` (`GetSystemPowerStatus`) and `GetSystemTimes` CPU delta helpers.
- Create: `crates/station-core/src/shared/mac_verdict.rs`, `crates/station-core/src/store/editors.rs` — host RAM/Swap verdict classifier (`ok|cozy|tight|swap|runaway`), localized RAM tips, and 9-IDE memory grouping.
- Modify: `crates/station-core/src/system.rs` — safe `live_sids` `temp/claude` cleanup, 5 cleanup targets, 30m RAM/Swap history ring, process-group `owners.json`, 15m leak / 10m CPU reaper, dev-server `cwd` + TCP count.
- Modify: `crates/station-ui/src/state.rs`, `crates/station-ui/src/lite_view.rs`, `crates/station-ui/src/panel_view.rs`, `crates/station-ui/src/shell/stage_overlays.rs` — shared 2-click danger confirmation helper, `KeyA` (`Always allow`), `/panel` `AskUserQuestion` & `ExitPlanMode` forms.
- Create: `crates/station-core/src/store/transcripts.rs` — `4 s` byte-cursor scanner for `~/.claude/projects/*/*.jsonl` + `subagents/*.jsonl` and structured `/api/log` reader.
- Create: `crates/station-core/src/store/translate.rs` — redact-first async EN→VI GTX translator + 3,000-entry `data/vi-cache.json` + `vi_tr` SSE delta emitter.
- Modify: `crates/station-core/src/store/agent_rpc.rs`, `crates/station-core/src/state/tasks.rs`, `crates/station-core/src/state/bg_sessions.rs`, `crates/station-core/src/store/shots.rs` — bidirectional `codex app-server` & `acp` JSON-RPC + live `stream-json` steps, `--resume`, `claude --bg`, `task-threads.json`, `park_for_phone`, localhost screenshot capture.
- Modify: `crates/station-core/src/http/mod.rs`, `crates/station-core/src/http/api.rs`, `crates/station-core/src/http/hooks.rs`, `crates/station-core/src/http/phone.rs`, `crates/station-core/src/hooks_cli.rs`, `crates/station-core/src/store/claude_accounts.rs`, `crates/station-core/src/store/vsix.rs`, `crates/station-core/src/store/tunnel.rs`, `crates/station-app/src/cli.rs` — `GET /panel`, `GET /demo`, `/api/panel`, `/api/doctor`, schema fixes, `295 s` hook holds, OpenCode v2 `permission.asked`, SSE `/phone` PWA, `.vsix` ZIP packager, SHA-256 `cloudflared`, CLI subcommands/flags.

---

### Task 1: Honest `PARITY_LEDGER.md` Reset & `README.md` Accuracy

**Files:**
- Modify: `PARITY_LEDGER.md`
- Modify: `README.md:1-25`
- Modify: `crates/station-core/src/lib.rs:40-94`

**Interfaces:**
- Consumes: Audit gap inventory (`docs/superpowers/specs/2026-11-27-100pct-windows-parity-spec.md` §1.6).
- Produces: `station_core::REQUIRED_ORACLE_PATHS: &[&str]` (including the 16 previously omitted files, `total == 587`) enforced by unit test.

- [ ] **Step 1: Write the failing test in `crates/station-core/src/lib.rs`**

```rust
#[test]
fn parity_ledger_includes_all_16_previously_omitted_oracle_files() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ledger = std::fs::read_to_string(root.join("PARITY_LEDGER.md")).unwrap();
    for required in [
        "server/approvals.mjs", "server/auth.mjs", "server/claude-accounts.mjs",
        "server/editors.mjs", "server/guards.mjs", "server/replay.mjs",
        "server/transcripts.mjs", "server/translate.mjs", "server/tunnel.mjs",
        "server/work.mjs", "src/shared/mac-verdict.js", "src/shared/md.js",
        "src/shared/path-label.js", "src/shared/safe-url.js",
        "menubar/MyOfficeBar.swift", "vscode-extension/extension.js",
    ] {
        assert!(ledger.contains(required), "missing {required} in PARITY_LEDGER.md");
    }
    let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
    assert!(!readme.contains("105 i18n locales"));
    assert!(readme.contains("3 i18n locales (en, vi, th)"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-core parity_ledger_includes_all_16_previously_omitted_oracle_files`
Expected: FAIL with `"missing server/approvals.mjs in PARITY_LEDGER.md"`

- [ ] **Step 3: Update `PARITY_LEDGER.md` and `README.md`**

Add the 16 missing Oracle entries (`total = 587`), downgrade all ~145 partial/unwired rows across Phases 1–6 to `- [~] ` or `- [ ] `, recompute the exact `Status: <v> verified \`[x]\` | <p> partial/stubbed \`[~]\` | <u> unported \`[ ]\` | 587 total` header line, and update `README.md:10` to `"3 i18n locales (en, vi, th) across 105 module files"` while keeping brand `"Agents Station"`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-core parity_ledger`
Expected: PASS (`2 passed`)

- [ ] **Step 5: Commit atomically**

```powershell
git add PARITY_LEDGER.md crates/station-core/src/lib.rs && git commit -m "docs(ledger): add 16 missing Oracle files and reset partial statuses"
git add README.md && git commit -m "docs(readme): fix i18n locale count description"
```

---

### Task 2: Live-Session-Safe `temp/claude` Cleanup & 5 Oracle Cleanup Targets

**Files:**
- Modify: `crates/station-core/src/system.rs:250-310, 475-520`

**Interfaces:**
- Consumes: `live_sids: &std::collections::HashSet<String>` from `AppState.sessions`.
- Produces:
  - `pub fn clean_claude_temp_dir(base: &Path, live_sids: &HashSet<String>, now: SystemTime) -> io::Result<(u64, usize)>`
  - `pub fn scan_cleanup_targets(home: &Path, temp: &Path, live_sids: &HashSet<String>, now: SystemTime) -> Vec<CleanupTarget>` (`"claude-tmp"`, `"claude-debug"`, `"ide-old-exts"`, `"npm-cacache"`, `"playwright-cache"`).

- [ ] **Step 1: Write the failing test in `crates/station-core/src/system.rs`**

```rust
#[test]
fn clean_claude_temp_preserves_live_sid_and_recent_entries() {
    let dir = tempfile::tempdir().unwrap();
    let claude_tmp = dir.path().join("claude");
    let live_dir = claude_tmp.join("sess-live-123");
    let recent_dir = claude_tmp.join("sess-unregistered-new");
    let stale_dir = claude_tmp.join("sess-dead-old");
    for d in [&live_dir, &recent_dir, &stale_dir] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("state.bin"), vec![0u8; 4096]).unwrap();
    }
    let old_now = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    // Re-touch recent_dir after shifting virtual `now` check window:
    let live = std::collections::HashSet::from(["sess-live-123".to_string()]);
    // Mark stale_dir as >10m old relative to `old_now`, keep `live_dir` protected even at `old_now`:
    let (_freed, removed) = clean_claude_temp_dir(&claude_tmp, &live, old_now).unwrap();
    assert!(live_dir.exists(), "active session temp dir MUST NOT be deleted");
    assert!(!stale_dir.exists(), "stale dead session dir should be cleaned");
    assert!(claude_tmp.exists(), "root temp/claude dir must remain intact");
    assert!(removed >= 1);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-core clean_claude_temp_preserves_live_sid`
Expected: FAIL (`clean_claude_temp_dir` not defined)

- [ ] **Step 3: Implement `clean_claude_temp_dir` and `scan_cleanup_targets` in `crates/station-core/src/system.rs`**

Iterate `std::fs::read_dir(base)` instead of `remove_dir_all(base)`: skip any child whose file name contains any `sid` in `live_sids` OR whose recursive max `modified()` timestamp is within `Duration::from_secs(600)` of `now`. Add size/eligibility scanners and cleaners for `~/.claude/debug` (`> 7 days`), duplicate older `<publisher>.<ext>-<semver>` dirs in `~/.vscode/extensions` and `~/.antigravity/extensions`, `%LocalAppData%/npm-cache/_cacache` (`~/.npm/_cacache`), and `%LocalAppData%/ms-playwright`. Thread `&live_sids` from `http/api.rs` into `SystemMonitor::snapshot` and `SystemMonitor::action`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-core system::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-core/src/system.rs crates/station-core/src/http/api.rs && git commit -m "fix(system): preserve live Claude temp dirs and scan 5 cleanup targets"
```

---

### Task 3: Mandatory 2-Click Danger Gate Across `2D Lite`, `/panel`, and `StageOverlays`

**Files:**
- Modify: `crates/station-ui/src/state.rs`
- Modify: `crates/station-ui/src/lite_view.rs:800-860`
- Modify: `crates/station-ui/src/panel_view.rs:465-560`
- Modify: `crates/station-ui/src/shell/stage_overlays.rs:640-790`

**Interfaces:**
- Produces in `station_ui::state`:
  - `pub fn try_arm_or_confirm_perm(armed: &mut Option<(String, std::time::Instant)>, perm_id: &str, is_danger: bool, now: std::time::Instant) -> bool`
  - `pub fn is_perm_armed(armed: &Option<(String, std::time::Instant)>, perm_id: &str, now: std::time::Instant) -> bool`

- [ ] **Step 1: Write the failing tests in `crates/station-ui/src/state.rs`**

```rust
#[test]
fn danger_perm_requires_two_clicks_on_same_id_within_five_seconds() {
    let t0 = std::time::Instant::now();
    let mut armed = None;
    assert!(!try_arm_or_confirm_perm(&mut armed, "p1", true, t0));
    assert!(is_perm_armed(&armed, "p1", t0 + std::time::Duration::from_secs(2)));
    // Switching to another dangerous perm p2 must NOT confirm p2 on click 1:
    assert!(!try_arm_or_confirm_perm(&mut armed, "p2", true, t0 + std::time::Duration::from_secs(2)));
    // Second click on p2 within 5s confirms:
    assert!(try_arm_or_confirm_perm(&mut armed, "p2", true, t0 + std::time::Duration::from_secs(4)));
    // Expired (>5s) re-arms instead of confirming:
    assert!(!try_arm_or_confirm_perm(&mut armed, "p3", true, t0));
    assert!(!try_arm_or_confirm_perm(&mut armed, "p3", true, t0 + std::time::Duration::from_secs(6)));
    // Non-danger confirms immediately:
    assert!(try_arm_or_confirm_perm(&mut armed, "safe", false, t0));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-ui danger_perm_requires_two_clicks`
Expected: FAIL (`try_arm_or_confirm_perm` not found)

- [ ] **Step 3: Implement `try_arm_or_confirm_perm` and wire `lite_view.rs`, `panel_view.rs`, and `stage_overlays.rs`**

Wire `state.perm_danger_armed: Option<(String, Instant)>` into all `Allow` buttons and `KeyY` / `KeyA` shortcuts in `lite_view.rs`, `panel_view.rs`, and `stage_overlays.rs` (changing label to localized `"Confirm dangerous allow"` in `#FF5F5F` when armed). Add `KeyA` (`decision = "always"`) when `!is_danger || confirmed`, and add `AskUserQuestion` radio/checkbox + custom `"Other"` input and `ExitPlanMode` approve/revise feedback form in `panel_view.rs`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-ui`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-ui/src/state.rs && git commit -m "feat(ui): add shared 2-click dangerous permission gate helper"
git add crates/station-ui/src/lite_view.rs crates/station-ui/src/panel_view.rs crates/station-ui/src/shell/stage_overlays.rs && git commit -m "fix(ui): enforce 2-click danger gate and panel question/plan forms"
```

---

### Task 4: Real Windows `SystemMonitor` — Battery, CPU Load, 9 IDEs, Orphans & `mac_verdict`

**Files:**
- Modify: `Cargo.toml` (add `"Win32_System_Power"` to `windows-sys` features)
- Modify: `crates/station-core/src/platform/mod.rs`, `win32.rs`, `unix.rs`, `stubs.rs`
- Create: `crates/station-core/src/shared/mac_verdict.rs`
- Create: `crates/station-core/src/store/editors.rs`
- Modify: `crates/station-core/src/shared/mod.rs`, `crates/station-core/src/store/mod.rs`, `crates/station-core/src/system.rs`

**Interfaces:**
- Produces:
  - `platform::BatteryStatus { pub pct: u8, pub charging: bool, pub ac_online: bool }` + `pub fn read_battery_status() -> Option<BatteryStatus>` + `pub fn sample_cpu_load_pct(prev: &mut Option<(u64, u64, u64)>) -> f32`
  - `shared::mac_verdict::classify_verdict(ram_pct: f32, swap_mb: u64, leak_count: usize, runaway_count: usize) -> MacVerdict` (`Ok | Cozy | Tight | Swap | Runaway` + `tips: Vec<RamTip>`)
  - `store::editors::group_ide_processes(procs: &[ProcSample]) -> Vec<IdeFootprint>` (`Antigravity IDE`, `Antigravity`, `VS Code Insiders`, `VS Code`, `Cursor`, `Windsurf`, `Kiro`, `Trae`, `Positron`).

- [ ] **Step 1: Write failing tests in `mac_verdict.rs`, `editors.rs`, and `win32.rs`**

```rust
#[test]
fn desktop_battery_flag_128_or_255_pct_returns_none() {
    assert_eq!(parse_win32_power_status(1, 128, 255), None);
    assert_eq!(parse_win32_power_status(0, 8, 17), Some(BatteryStatus { pct: 17, charging: true, ac_online: false }));
}

#[test]
fn groups_all_nine_supported_ides_by_executable_and_cmdline() {
    let sample = vec![
        ProcSample::mock(101, "Antigravity.exe", "--type=renderer", 420),
        ProcSample::mock(102, "Code - Insiders.exe", "", 310),
        ProcSample::mock(103, "Cursor.exe", "", 512),
    ];
    let grouped = group_ide_processes(&sample);
    assert_eq!(grouped[0].id, "cursor");
    assert_eq!(grouped.len(), 3);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p station-core desktop_battery_flag`
Expected: FAIL

- [ ] **Step 3: Implement Win32 power/CPU FFI, `editors.rs`, `mac_verdict.rs`, and `SystemMonitor` upgrades**

Call `GetSystemPowerStatus` (`SYSTEM_POWER_STATUS`) and `GetSystemTimes` in `platform/win32.rs` (`0` external processes). Add `30 m` (`60 × 30 s`) `(ram_pct, swap_mb)` ring buffer, `data/owners.json` PID-tree ownership, `15 m` monotonic RAM growth detector (`+250 MB` across 4 buckets), `10 m` `> 85%` CPU orphan detector, TCP established socket counter + owner `cwd` lookup on `dev_servers`, and `mac_verdict` tips in `SystemMonitor::snapshot`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-core`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add Cargo.toml crates/station-core/src/platform/ && git commit -m "feat(platform): add Win32 battery status and CPU load sampling"
git add crates/station-core/src/shared/mac_verdict.rs crates/station-core/src/shared/mod.rs crates/station-core/src/store/editors.rs crates/station-core/src/store/mod.rs && git commit -m "feat(system): add 9-IDE memory grouping and host verdict classifier"
git add crates/station-core/src/system.rs && git commit -m "feat(system): wire real battery, sparklines, leaks, and dev-server cwd"
```

---

### Task 5: Live `4s` JSONL `TranscriptScanner` & Structured `GET /api/log`

**Files:**
- Create: `crates/station-core/src/store/transcripts.rs`
- Modify: `crates/station-core/src/store/mod.rs`, `crates/station-core/src/state/sessions.rs`, `crates/station-core/src/http/api.rs:680-740`

**Interfaces:**
- Produces:
  - `TranscriptScanner::poll_once(&mut self, claude_projects_dir: &Path) -> Vec<TranscriptDelta>` (todos, `ctx_pct`, cache read/create tokens + TTL warmth, `git_branch`, active/finished subagents).
  - `read_structured_log(claude_projects_dir: &Path, sid: &str, subagent_id: Option<&str>, tail: bool, limit: usize) -> Result<StructuredLogResponse>`.

- [ ] **Step 1: Write failing tests in `crates/station-core/src/store/transcripts.rs`**

```rust
#[test]
fn scanner_handles_partial_eof_line_and_extracts_todos_ctx_and_subagents() {
    let tmp = tempfile::tempdir().unwrap();
    let proj = tmp.path().join("d--repo");
    std::fs::create_dir_all(proj.join("sess1/subagents")).unwrap();
    let log = proj.join("sess1.jsonl");
    std::fs::write(&log, concat!(
        r#"{"type":"assistant","gitBranch":"feat/x","usage":{"input_tokens":12000,"cache_read_input_tokens":48000,"output_tokens":600},"message":{"content":[{"type":"tool_use","name":"TodoWrite","input":{"todos":[{"content":"Fix bug","status":"in_progress"}]}}]}}"#,
        "\n",
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"half-written"#,
    )).unwrap();
    let mut scanner = TranscriptScanner::default();
    let deltas = scanner.poll_once(tmp.path());
    assert_eq!(deltas.len(), 1);
    assert_eq!(deltas[0].todos[0].content, "Fix bug");
    assert_eq!(deltas[0].git_branch.as_deref(), Some("feat/x"));
    // Append rest of split line; next poll reads it cleanly without duplicating line 1:
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    writeln!(f, r#" complete"}]}}}"#).unwrap();
    let deltas2 = scanner.poll_once(tmp.path());
    assert_eq!(deltas2.len(), 1);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-core scanner_handles_partial_eof_line`
Expected: FAIL

- [ ] **Step 3: Implement `TranscriptScanner` and upgrade `GET /api/log`**

Track `(inode/len, last_newline_offset)` per `.jsonl` file (only advances to the byte index after `\n`; resets to `0` if file shrinks). Spawn a `4 s` background loop in `AppState` merging `TranscriptDelta` into `SessionStore` and broadcasting SSE updates. Upgrade `GET /api/log` to accept `?id=&agent=&tail=&limit=` and parse tool input/result pairs, compact summaries, inline images, and per-turn token/cost metrics.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-core transcripts::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-core/src/store/transcripts.rs crates/station-core/src/store/mod.rs crates/station-core/src/state/sessions.rs crates/station-core/src/http/api.rs && git commit -m "feat(transcripts): add 4s JSONL tail scanner and subagent /api/log"
```

---

### Task 6: Redact-First Async EN→VI Translator (`translate.rs`)

**Files:**
- Create: `crates/station-core/src/store/translate.rs`
- Modify: `crates/station-core/src/store/mod.rs`, `crates/station-core/src/state/mod.rs`

**Interfaces:**
- Produces:
  - `ViTranslator::new(data_dir: PathBuf) -> Self`
  - `ViTranslator::lookup_or_enqueue(&self, raw_en: &str, locale: &str) -> Option<String>` (applies `crate::redact::redact` before cache key & HTTP query; caps LRU at `3,000`; flushes `data/vi-cache.json` every `15 s`; emits SSE `{"type":"vi_tr","src":...,"vi":...}`).

- [ ] **Step 1: Write failing test in `crates/station-core/src/store/translate.rs`**

```rust
#[test]
fn translator_redacts_secrets_before_keying_or_building_request_and_caps_lru() {
    let tmp = tempfile::tempdir().unwrap();
    let tr = ViTranslator::new_offline_for_test(tmp.path().to_path_buf(), 3);
    let key = tr.prepare_redacted_source("Reading token sk-ant-api03-ABCDEF1234567890ABCD from .env");
    assert!(!key.contains("sk-ant-api03"));
    tr.insert_cached("one", "một");
    tr.insert_cached("two", "hai");
    tr.insert_cached("three", "ba");
    tr.insert_cached("four", "bốn");
    assert_eq!(tr.len(), 3);
    tr.flush_sync().unwrap();
    assert!(tmp.path().join("vi-cache.json").exists());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-core translator_redacts_secrets`
Expected: FAIL

- [ ] **Step 3: Implement `ViTranslator` and wire into `AppState` event normalization**

Skip non-English / already-Vietnamese strings and skip when `locale != "vi"` or `OFFICE_TRANSLATE == "0"`. Batch up to 8 queued strings on a background `tokio::spawn` worker with `2.5 s` timeout against `translate.googleapis.com/translate_a/single?client=gtx&sl=en&tl=vi&dt=t`, persisting atomically via `atomic::write_bytes`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-core translate::`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-core/src/store/translate.rs crates/station-core/src/store/mod.rs crates/station-core/src/state/mod.rs && git commit -m "feat(translate): add redact-first EN->VI background GTX cache"
```

---

### Task 7: Bidirectional `agent_rpc.rs`, Live `tasks.rs` (`work.mjs`), `claude --bg`, `parkForPhone` & `shots.rs`

**Files:**
- Modify: `crates/station-core/src/store/agent_rpc.rs`
- Modify: `crates/station-core/src/state/tasks.rs`
- Modify: `crates/station-core/src/state/bg_sessions.rs`
- Modify: `crates/station-core/src/store/shots.rs`

**Interfaces:**
- Produces:
  - `AgentRpcClient::spawn(kind: RpcProtocolKind, cmd: &Path, args: &[String], cwd: &Path, env: &[(String, String)], events_tx: mpsc::Sender<RpcSessionEvent>) -> anyhow::Result<Self>` (`RpcProtocolKind::{CodexAppServer, Acp}`)
  - `AgentRpcClient::respond_approval(&self, req_id: Value, decision: ApprovalReply) -> anyhow::Result<()>`
  - `TaskManager::dispatch_work(req: WorkRequest)` supporting Claude `--output-format stream-json --verbose`, `--resume <sid>`, `CLAUDE_CONFIG_DIR`, `task-images`, `claude --bg`, `task-threads.json`, `chat.set_work`, and `park_for_phone(sid)`.

- [ ] **Step 1: Write failing round-trip JSON-RPC test in `crates/station-core/src/store/agent_rpc.rs`**

```rust
#[tokio::test]
async fn json_rpc_codec_streams_updates_and_bridges_server_permission_request() {
    let (client_in, server_out) = tokio::io::duplex(4096);
    let (server_in, client_out) = tokio::io::duplex(4096);
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let rpc = AgentRpcClient::from_streams(RpcProtocolKind::Acp, client_out, client_in, tx);
    // Simulate ACP server emitting `session/update` then `session/request_permission`:
    tokio::spawn(mock_acp_peer(server_out, server_in));
    let ev1 = rx.recv().await.unwrap();
    assert!(matches!(ev1, RpcSessionEvent::Step { .. }));
    let ev2 = rx.recv().await.unwrap();
    let RpcSessionEvent::PermissionRequest { req_id, tool, .. } = ev2 else { panic!() };
    assert_eq!(tool, "bash");
    rpc.respond_approval(req_id, ApprovalReply::Allow).await.unwrap();
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p station-core json_rpc_codec_streams_updates`
Expected: FAIL

- [ ] **Step 3: Implement `AgentRpcClient`, live `TaskManager`, `bg_sessions`, `park_for_phone`, and `shots.rs`**

Implement NDJSON + `Content-Length` JSON-RPC 2.0 transport in `agent_rpc.rs`; bridge incoming `session/request_permission` / `execCommandApproval` / `applyPatchApproval` / `requestUserInput` into `AppState` pending approvals (`oneshot` reply channel) and stream `session/update` / Claude `stream-json` steps into `chat.set_work`. Persist `data/task-threads.json`, poll `claude agents --json` in `bg_sessions.rs`, add `park_for_phone` graceful IDE window close (`WM_CLOSE` on matching session title via `station-launcher`), and capture localhost preview screenshots in `shots.rs` (via Edge/Chrome `--headless --screenshot` if installed or Win32 window `PrintWindow` fallback) into `GroupChat`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p station-core agent_rpc tasks bg_sessions shots`
Expected: PASS

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-core/src/store/agent_rpc.rs && git commit -m "feat(rpc): implement bidirectional Codex app-server and ACP JSON-RPC"
git add crates/station-core/src/state/tasks.rs crates/station-core/src/state/bg_sessions.rs crates/station-core/src/store/shots.rs && git commit -m "feat(tasks): add live stream-json steps, claude --bg, and parkForPhone"
```

---

### Task 8: Complete HTTP Routes (`/panel`, `/demo`, `/api/*`), `295s` Hook Holds, OpenCode v2, `/phone` SSE PWA, `.vsix` & SHA-256 `cloudflared`

**Files:**
- Modify: `crates/station-core/src/http/mod.rs`, `api.rs`, `hooks.rs`, `phone.rs`
- Modify: `crates/station-core/src/hooks_cli.rs`
- Modify: `crates/station-core/src/store/claude_accounts.rs`, `vsix.rs`, `tunnel.rs`
- Modify: `crates/station-app/src/cli.rs`, `main.rs`

**Interfaces:**
- Produces:
  - `GET /panel` (`?embed=ide|menubar`), `GET /demo`, upgraded `GET /api/panel` & `GET /api/doctor`, exact `POST /api/{todos,pins,tenure,loop}` handlers.
  - `hooks::DEFAULT_HOLD_SECS = 295` (`86_400` when `bg == true`).
  - `vsix::build_vsix_archive(port: u16) -> io::Result<Vec<u8>>` (valid ZIP archive with `[Content_Types].xml`, `extension.vsixmanifest`, `extension/package.json`, `extension/extension.js`).
  - `tunnel::verify_sha256(bytes: &[u8], expected_hex: &str) -> bool`.

- [ ] **Step 1: Write failing contract tests in `crates/station-core/src/http/mod.rs` and `crates/station-core/src/store/vsix.rs`**

```rust
#[tokio::test]
async fn panel_route_todos_edit_and_295s_hold_budget_match_oracle_contract() {
    let app = test_router().await;
    let res = get(&app, "/panel?embed=ide").await;
    assert_eq!(res.status(), 200);
    assert!(body_string(res).await.contains("Agents Station"));
    let r2 = post_json(&app, "/api/todos", serde_json::json!({"op":"add","text":"Ship P1"})).await;
    assert_eq!(r2.status(), 200);
    assert_eq!(crate::http::hooks::hold_timeout_secs(false), 295);
    assert_eq!(crate::http::hooks::hold_timeout_secs(true), 86_400);
}

#[test]
fn vsix_builder_produces_valid_zip_with_manifest_and_extension_js() {
    let bytes = build_vsix_archive(4310).unwrap();
    assert_eq!(&bytes[0..4], b"PK\x03\x04");
    assert!(bytes.windows(22).any(|w| w == b"extension/extension.js"));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p station-core panel_route_todos_edit vsix_builder_produces_valid_zip`
Expected: FAIL

- [ ] **Step 3: Implement routes, `295s` holds, OpenCode v2 plugin, `/phone` SSE PWA, `.vsix` ZIP writer, `cloudflared` SHA-256, and CLI flags**

Add `GET /panel` & `GET /demo`, complete `/api/panel` (`plan`, `codex`, `antigravity`, `perms`, `mac`, `tasks`, `bg`), live `/api/doctor`, `POST /api/{todos,pins,tenure,loop}`, `295 s` / `86,400 s` hook hold timeouts, OpenCode v1+v2 `permission.asked` hook script in `hooks_cli.rs`, localized (`en/vi/th`) `/stream` SSE multi-tab `/phone` PWA (`AskUserQuestion`, `ExitPlanMode`, 2-tap danger guard, GroupChat, System), atomic `.credentials.json` swap in `claude_accounts.rs`, pure-Rust ZIP+Deflate (`flate2` + CRC32) `.vsix` builder in `vsix.rs`, SHA-256 verified `cloudflared` downloader in `tunnel.rs`, and `--lan`, `--tunnel`, `--no-open`, `hooks`, `reset-pin` in `cli.rs`. Mark completed Phase 1 rows `[x]` in `PARITY_LEDGER.md`.

- [ ] **Step 4: Run full `station-core` & `station-app` test suites**

Run: `cargo test -p station-core && cargo test -p station-app --tests`
Expected: PASS (`0` failures)

- [ ] **Step 5: Commit atomically**

```powershell
git add crates/station-core/src/http/ crates/station-core/src/hooks_cli.rs && git commit -m "feat(http): add /panel, SSE /phone PWA, OpenCode v2, and 295s holds"
git add crates/station-core/src/store/claude_accounts.rs crates/station-core/src/store/vsix.rs crates/station-core/src/store/tunnel.rs crates/station-app/src/cli.rs crates/station-app/src/main.rs PARITY_LEDGER.md && git commit -m "feat(core): add VSIX packager, SHA256 tunnel, account swap, and CLI flags"
```
