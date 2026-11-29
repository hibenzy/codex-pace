# Codex Pace

Codex Pace is a local-first monitor for Codex quota windows and usage pace. It compares quota use with elapsed window time, preserving dynamic windows and uncertainty instead of assuming fixed periods.

## CLI

Build or run directly from the workspace:

```powershell
cargo run -p pace-cli --bin codex-pace -- status
cargo run -p pace-cli --bin codex-pace -- status --json
cargo run -p pace-cli --bin codex-pace -- refresh
cargo run -p pace-cli --bin codex-pace -- doctor
```

`status` and `refresh` each start a Codex App Server process, perform a live `account/rateLimits/read`, calculate pacing, print the result, and shut the process down. Neither command reads a cache or writes history. `refresh` is a one-shot live read; automatic/background refresh is not implemented. JSON uses `schemaVersion: 1`; unavailable calculations are `null` with a reason rather than fabricated zeroes. Diagnostics and failures go to stderr for `status --json`.

The core also accepts earlier sanitized snapshots for cross-snapshot quality checks (sliding reset anchors, bucket/duration changes, probable resets, and stale observations). Current CLI commands have no snapshot history source, so each analyzes a single live snapshot and reports its current quality; these cross-snapshot checks become active when a caller supplies history.

The `pace-storage` crate provides a versioned local SQLite store, idempotent writes per timestamp/window, history queries, and a default 90-day retention cleanup. The desktop refresh service uses it; CLI commands remain stateless.

`doctor` checks the detected executable/version and advertised stdio interface, initializes the App Server, reads live quota data, and tests SQLite create/write/read through the bundled `pace-storage` implementation using a temporary database. It removes that database and does not require a separate `sqlite3` executable.

To select another Codex executable, set a process-scoped path before invoking a command:

```powershell
$env:CODEX_PACE_CODEX = 'C:\path\to\codex.exe'
cargo run -p pace-cli --bin codex-pace -- status --json
Remove-Item Env:CODEX_PACE_CODEX
```

The adapter reads that executable's local `app-server --help` and chooses an advertised stdio invocation. It does not read or persist authentication tokens.

## Keep the diagnostic probe

`pace-probe` remains available for sanitized protocol diagnostics:

```powershell
cargo run -p pace-cli --bin pace-probe
```

It prints the detected version, selected App Server command, response source, and discovered quota windows. Account identifiers and unrelated response fields are discarded.

## Desktop development build

```powershell
Push-Location src-tauri
..\ui\node_modules\.bin\tauri.cmd dev
Pop-Location
```

The desktop uses the same adapter and `pace-core` calculations as the CLI. It refreshes every 60 seconds, stores sanitized snapshots in the OS application-data directory, and stays active when the main window is closed to the tray. A history database failure does not suppress the current live quota result; it only limits quality analysis to the current observation. Repeated refresh failures use capped exponential backoff. The Phase 19 Windows baseline was user-reported accepted for tray, refresh, recovery, sleep/resume, notifications, shutdown, and no-console-flash behavior. Version 0.1.25 adds the reset-credit panel; its installer was built but has not yet been installed for visual acceptance.

For desktop quota refresh, Codex Pace prefers the Codex Desktop bundled executable when it is installed, because that App Server may provide richer account reset details. `CODEX_PACE_CODEX` remains an explicit process-scoped override; if no desktop binary is found, the desktop falls back to PATH. The standalone CLI and `pace-probe` continue to use PATH by default. Every selected executable is still checked for its version and locally advertised stdio syntax.

Windows desktop builds suppress console windows for the Codex CLI/App Server child processes, including version/help checks and manual or periodic refreshes. The separate CLI tools continue to use the terminal as expected.

The dashboard includes the usage/time comparison, stored-history graph, reset countdown, core pace metrics, and the available usage-limit reset count with any per-reset expiry details returned by Codex. Active projects and sessions appear below the quota information. Settings configure refresh interval, launch-at-login, startup visibility, retention, classification thresholds, and optional transition notifications (disabled by default). Notifications have transition/de-duplication guards; the user reported successful notification delivery in the installed Windows acceptance run.

The optional Codex Cat track has started: PET-01 provides a versioned, sanitized presentation snapshot and pure state mapper. PET-02 adds an on-demand Windows mini floating window, available from the tray and hidden by default. PET-03 bundles the `Pace` animated cat as a transparent local sprite atlas with a still fallback. Task and quota states rotate through suitable atlas actions about every 14 seconds; the sprite now runs at 3–3.5 frames per second. See [docs/pet.md](docs/pet.md) for the current implementation and acceptance status.

The desktop display supports Simplified Chinese and English. New installations default to Simplified Chinese; change the display language in Settings and save to persist it. Dashboard text, tray menu/tooltips, and notifications follow the selected language. CLI human-readable output remains English; JSON field names and status enums are language-neutral and stable.

## Platform support

Windows x64 is the current desktop target. macOS and Linux support is deferred until the Windows release is stable.

## Windows installer

The current x64 NSIS installer is built at:

```text
target\release\bundle\nsis\Codex Pace_0.1.25_x64-setup.exe
```

The active-session dashboard displays Codex's stored session title, your latest question, and the latest Codex reply. Session titles are read from Codex's local state database in read-only mode. When hook excerpts are empty, the desktop App Server supplies the latest conversation messages; only redacted excerpts are held in memory, and hook session IDs are matched by SHA-256.

Build it from PowerShell with:

```powershell
Push-Location src-tauri
..\ui\node_modules\.bin\tauri.cmd build --bundles nsis
Pop-Location
```

## Optional Codex MCP tools

The local read-only MCP server exposes `get_codex_pace`, `get_codex_windows`, and `get_codex_pace_history`. It uses the same App Server adapter and `pace-core`; history is read from the desktop SQLite database. Install the executable and register it in the current Codex user's configuration:

```powershell
cargo install --path crates/pace-mcp
codex mcp add codex-pace -- codex-pace-mcp
codex mcp list
```

The registration command changes Codex's user-level config when you run it. The packaged skill is in `plugin/skills/codex-pace/SKILL.md`; the plugin marketplace has not been installed or activated in Codex during this development run. The MCP stdio server was exercised with both the 2025 handshake protocol and the 2026 discovery protocol, and a live `get_codex_pace` call returned successfully.

## Development checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo test --workspace
Push-Location ui
npm ci
npm run typecheck
npm run lint
Pop-Location
```

See [docs/protocol.md](docs/protocol.md) for local protocol observations, [docs/base-verification.md](docs/base-verification.md) for Windows acceptance evidence, and [DEVELOPMENT_PLAN.md](DEVELOPMENT_PLAN.md) for phase status. The Windows Phase 19 baseline is recorded as BASE-VERIFIED; Codex Cat remains an optional presentation layer.
