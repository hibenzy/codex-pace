# Codex Pace

Codex Pace is a local-first monitor for Codex quota windows and usage pace. The first usable milestone is a Rust CLI backed by the installed Codex App Server; desktop UI, plugin/MCP, history storage, and pet work are not part of this milestone.

## CLI

Build or run directly from the workspace:

```powershell
cargo run -p pace-cli --bin codex-pace -- status
cargo run -p pace-cli --bin codex-pace -- status --json
cargo run -p pace-cli --bin codex-pace -- refresh
cargo run -p pace-cli --bin codex-pace -- doctor
```

`status` and `refresh` each start a Codex App Server process, perform a live `account/rateLimits/read`, calculate pacing, print the result, and shut the process down. Neither command reads a cache or writes history. `refresh` is a one-shot live read; automatic/background refresh is not implemented. JSON uses `schemaVersion: 1`; unavailable calculations are `null` with a reason rather than fabricated zeroes. Diagnostics and failures go to stderr for `status --json`.

`doctor` checks the detected executable/version and advertised stdio interface, initializes the App Server, reads live quota data, and tests SQLite create/write/read in a temporary database when `sqlite3` is on `PATH` (or `CODEX_PACE_SQLITE3` is set). It removes that temporary database. If SQLite is unavailable, it reports the check as not verified. The check does not implement Phase 7 history storage.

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

See [docs/protocol.md](docs/protocol.md) for local protocol observations and [DEVELOPMENT_PLAN.md](DEVELOPMENT_PLAN.md) for phase status. The CLI milestone does not satisfy BASE-VERIFIED and does not authorize pet implementation.
