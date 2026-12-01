# Agents Station

Native Rust 3D multi-agent office & GUI harness launcher — a zero-cut, low-RAM rebuild of [`my-station`](https://github.com/BoyinGlasses/my-station) powered by **Bevy (`wgpu`)** + **`bevy_egui`** + **Axum/Tokio** + native **Win32** APIs.

## Why Agents Station?
- **Extreme RAM reduction on 8 GB hosts:** replaces Chromium/WebGL (~2.2–2.4 GB RAM) and Node/Next.js + periodic Windows PowerShell spikes (+70–123 MB) with a single native binary:
  - System Tray background daemon: **≤ 45 MB Private** (0 PowerShell spawns)
  - 2D Lite / Machine Panel: **≤ 110 MB Private**
  - Full 3D Pro / HQ Office: **≤ 300–380 MB Private**
- **100% Feature Parity:** full drop-in compatibility with `my-station` port `4310`, `data/` schemas, hooks (`claude`, `codex`, `opencode`, `antigravity`), OTLP telemetry, `/phone` PWA + Web Push, 3 layouts (`cozy` 9 desks, `pro` 12 desks, `hq` 44 desks), 3 disposable backdrops (`city`, `countryside`, `beach`), chibi rig, street life, and 3 i18n locales (`en`, `vi`, `th`) compiled as JSON locale bundles.
- **Native GUI Harness Launcher:** auto-detects installed desktop harness apps (`Claude`, `Codex`, `OpenCode`, `Antigravity`, plus user-defined custom apps), ensures hooks are wired, and focuses or launches the GUI app directly without spawning a terminal.

## Quick Start (`v0.1.0` Portable Windows Release)

### Requirements
- **OS:** Windows 10 or Windows 11 (x64)
- **GPU:** DirectX 12 or Vulkan-capable graphics adapter (`--lite` and `--panel` disable 3D PBR to keep RAM minimal on integrated GPUs)

### Portable Folder Layout
Keep `agents-station.exe` and the `assets/` directory together in the same folder:

```text
AgentsStation/
├── agents-station.exe
└── assets/
    ├── brands/
    ├── fonts/
    ├── i18n/
    ├── thumbs/
    ├── vehicles/
    └── icon-512.png
```

Runtime state (`prefs.json`, sessions, PIN, logs) writes to `data/` next to `agents-station.exe` when writable, and automatically falls back to `%LOCALAPPDATA%\AgentsStation\data` if the application folder is read-only (override anytime with `OFFICE_DATA_DIR`).

### Launching & System Tray Behavior
- **Standard launch:** run `agents-station.exe` (or `agents-station.exe gui`). This starts the persistent System Tray daemon (hosting HTTP/SSE on `127.0.0.1:4310`) and opens the 3D office window.
- **Close to Tray:** closing the office window exits only the GUI worker while keeping the tray icon and `:4310` telemetry server alive (controlled by the Close-to-Tray setting). Right-click the tray icon for **Open 3D Office**, **Open 2D Lite**, or **Quit**.
- **Common flags:**
  - `--lite` — launch directly in 2D Lite mode
  - `--panel` — launch compact `420x640` panel mode
  - `--no-open` — start only the background tray daemon and `:4310` server
  - `--gpu auto|integrated|discrete` — choose GPU adapter preference
  - `--port <PORT>` — override port `4310` (or `OFFICE_PORT`)

### Connecting the 4 Supported Agents
You can wire hooks directly from the in-app **Launchers / Settings** UI or via CLI:

```powershell
.\agents-station.exe hooks install --agent claude
.\agents-station.exe hooks install --agent codex
.\agents-station.exe hooks install --agent opencode
.\agents-station.exe hooks install --agent antigravity
.\agents-station.exe doctor
```

Use `.\agents-station.exe install --agent claude` to install hooks together with any detected IDE VSIX panels (`VS Code`, `Cursor`, `Windsurf`, `Antigravity`).

### Enabling Phone Companion (LAN & Cloudflare Tunnel)
- **Local Wi-Fi / LAN:** launch with `agents-station.exe --lan` (binds `0.0.0.0:4310`), then open the **Phone** modal in-app to scan the pairing QR code and view the PIN (`agents-station.exe pin` / `agents-station.exe reset-pin`).
- **Remote Tunnel (`cloudflared`):** install Cloudflare Tunnel CLI once:
  ```powershell
  winget install Cloudflare.cloudflared
  ```
  Then enable the tunnel from the in-app **Phone** modal, or start with `agents-station.exe --tunnel` (or `agents-station.exe --tunnel serve --lan` for headless server mode).

## Building from Source (8 GB RAM / Windows Guardrails)
`.cargo/config.toml` keeps `[build] jobs = 1` and single-thread compiler/runtime environment defaults (`CARGO_BUILD_JOBS=1`, `RAYON_NUM_THREADS=1`, `TOKIO_WORKER_THREADS=2`) without pinning a machine-specific `target-dir`.

On an 8 GB RAM Windows host, always redirect `CARGO_TARGET_DIR` off `C:`, target **one crate at a time** with `-j 1`, and never run concurrent `cargo` builds:

```powershell
$env:CARGO_TARGET_DIR = "D:/mystation/cargo-target"
cargo build -j 1 --release -p station-app --bin agents-station
```

To refresh compiled i18n JSON bundles, brand assets, and TTF fonts from a sibling `my-station` checkout (requiring `woff2-tool` feature on `station-ui`):

```powershell
$env:CARGO_TARGET_DIR = "D:/mystation/cargo-target"
node scripts/sync-assets.mjs
```

## Planning & Architecture Documents
- [Design Spec & 100% Parity Ledger](docs/superpowers/specs/2026-11-25-agents-station-design.md)
- [Plan 0 — Workspace Bootstrap, 8 GB Guard & Screenshot Harness](docs/superpowers/plans/2026-11-25-agents-station-p0-bootstrap.md)
- [Plan 1 — Full Backend Parity (`station-core`) & Native GUI Harness Launcher (`station-launcher`)](docs/superpowers/plans/2026-11-25-agents-station-p1-core-and-launcher.md)

## License
[MIT](LICENSE)
