# Codex Pace — DEVELOPMENT_PLAN.md

## 1. Development strategy

Build Codex Pace incrementally.

Do not start with the graphical interface.

First prove that Codex rate-limit data can be retrieved reliably and normalized.

Development order:

```text
Protocol spike
    ↓
pace-core
    ↓
CLI
    ↓
desktop tray MVP
    ↓
history / charts
    ↓
Codex plugin
```

This keeps protocol risk separate from UI work.

---

# 2. Phase 0 — Repository bootstrap

## Goal

Create a clean Rust workspace and frontend skeleton.

## Tasks

Create:

```text
Cargo.toml
crates/pace-core
crates/codex-app-server
crates/pace-storage
crates/pace-cli
src-tauri
ui
fixtures
docs
```

Configure:

```text
rustfmt
clippy
TypeScript strict mode
ESLint
basic CI
```

Add:

```text
AGENTS.md
ARCHITECTURE.md
DEVELOPMENT_PLAN.md
README.md
```

## Acceptance criteria

The following must succeed:

```text
cargo check --workspace
cargo test --workspace
npm run typecheck
```

No application functionality is required yet.

---

# 3. Phase 1 — App Server protocol spike

## Goal

Prove that the installed Codex App Server can return rate-limit information for the currently authenticated user.

## Tasks

Implement a temporary diagnostic executable:

```text
pace-probe
```

It should:

1. locate `codex`;
2. determine supported App Server stdio startup syntax;
3. start the App Server;
4. perform initialization;
5. call:

```text
account/rateLimits/read
```

6. print a sanitized JSON response;
7. terminate cleanly.

Do not print credentials.

## Output example

```json
{
  "limits": [
    {
      "limitId": "codex",
      "window": "primary",
      "usedPercent": 31,
      "windowDurationMins": 10080,
      "resetsAt": 1780000000
    }
  ]
}
```

## Important

Do not require both:

```text
300 minutes
10080 minutes
```

The probe succeeds if at least one valid rate-limit snapshot is returned.

## Acceptance criteria

A real ChatGPT Plus account can run:

```text
pace-probe
```

and receive at least one valid quota window.

The program handles:

```text
missing secondary window
multiple limit IDs
missing duration
missing reset timestamp
```

without crashing.

---

# 4. Phase 2 — App Server adapter

## Goal

Replace the diagnostic code with a reusable library.

## Tasks

Implement:

```text
CodexLocator
AppServerProcess
JsonRpcTransport
CodexAppServerClient
```

Add request IDs.

Handle:

```text
stdout protocol stream
stderr logs
process exit
request timeout
invalid JSON
RPC errors
```

Implement:

```rust
read_rate_limits()
```

Add fixture tests.

## Acceptance criteria

Protocol code is entirely contained in:

```text
crates/codex-app-server
```

No Tauri dependency exists there.

---

# 5. Phase 3 — Normalized quota model

## Goal

Convert upstream protocol structures into stable internal types.

## Tasks

Implement:

```text
QuotaSnapshot
QuotaWindow
QuotaWindowKey
WindowSlot
```

Support:

```text
legacy rateLimits
rateLimitsByLimitId
primary
secondary
multiple limit IDs
```

Deduplicate legacy and multi-bucket representations.

Prefer the newer multi-bucket representation when present.

## Acceptance criteria

Fixtures covering at least:

```text
5h + weekly
weekly only
primary only
multiple limit IDs
missing reset timestamp
missing duration
unknown fields
```

all parse successfully.

---

# 6. Phase 4 — Pace calculation engine

## Goal

Implement the main product value.

## Tasks

Implement:

```text
elapsed_fraction
pace_delta_pp
pace_ratio
remaining_sustainable_ratio
projected_total_usage
remaining_duration
classification
```

Keep all functions deterministic where possible.

Inject current time instead of calling the system clock deep inside calculations.

Example:

```rust
analyze_window(
    window,
    now,
    config,
)
```

## Unit tests

Test:

```text
50% usage / 50% time
60% usage / 40% time
20% usage / 70% time
0% usage
100% usage
window start
window end
past reset
future start
missing fields
```

## Acceptance criteria

Given:

```text
usage = 61%
elapsed = 43%
```

the engine returns approximately:

```text
pace_delta_pp = +18
pace_ratio = 1.42
remaining_sustainable_ratio = 0.68
```

---

# 7. Phase 5 — Data-quality engine

## Goal

Prevent misleading pace values when backend quota metadata is unstable.

## Tasks

Implement comparison with previous snapshots.

Detect:

```text
sliding reset anchor
bucket disappearance
bucket appearance
duration change
probable reset
stale data
```

Create:

```text
DataQuality
QuotaEvent
```

At minimum:

```text
Reliable
InsufficientData
AnchorUncertain
BackendChanged
Stale
```

## Acceptance criteria

When repeated zero-usage samples have a reset time that moves forward approximately with wall-clock time, mark:

```text
AnchorUncertain
```

and suppress authoritative pace metrics. Keep elapsed-time progress visible when duration and reset time are valid; its formula is independent of quota usage and should not be cleared by the quality suppression.

---

# 8. Phase 6 — CLI MVP

## Goal

Create the first genuinely usable Codex Pace interface before graphical UI work.

## Commands

Implement:

```text
codex-pace status
codex-pace status --json
codex-pace refresh
codex-pace doctor
```

Possible future:

```text
codex-pace history
```

## `doctor`

Check:

```text
Codex executable found
Codex version
App Server starts
RPC initialization works
authentication available
rate limits readable
SQLite writable
```

Never display secrets.

## Acceptance criteria

Running:

```text
codex-pace status
```

produces a concise pacing report.

This milestone is the first usable release:

```text
v0.1.0-cli
```

---

# 9. Phase 7 — SQLite history

## Goal

Collect enough data for trend analysis and anomaly detection.

## Tasks

Implement:

```text
database initialization
schema migrations
snapshot insertion
history query
retention cleanup
```

Default retention:

```text
90 days
```

Prevent duplicate samples where reasonable.

## Acceptance criteria

Restarting Codex Pace does not lose historical samples.

No credential information is stored.

---

# 10. Phase 8 — Tauri desktop shell

## Goal

Create the Windows desktop application.

## Tasks

Set up:

```text
Tauri 2
React
TypeScript
Vite
```

Connect Tauri commands to Rust services.

Initial window:

```text
current usage
time progress
pace delta
pace ratio
reset countdown
refresh status
```

## Acceptance criteria

The desktop UI displays exactly the same calculated values as:

```text
codex-pace status
```

for the same snapshot.

No calculation formula exists independently in JavaScript.

---

# 11. Phase 9 — System tray

## Goal

Make Codex Pace useful without keeping a window open.

## Tasks

Add tray menu:

```text
Open Codex Pace
Refresh now
Pause monitoring
Settings
Quit
```

Tooltip example:

```text
Weekly +18pp ahead · 61% used
```

Clicking the tray icon should open or focus the dashboard.

Closing the dashboard should normally minimize to tray rather than terminate the monitor.

## Acceptance criteria

Codex Pace can run for an extended development session without a visible main window.

---

# 12. Phase 10 — Shared usage/time visualization

## Goal

Make the key pacing concept visually obvious.

## Preferred visualization

Each quota card should use one shared 0–100% scale.

Example:

```text
0%                                      100%

Usage █████████████████████ 61%
Time  ───────────────▲       43%

             +18pp ahead
```

Alternative presentation:

```text
────────────────────────────────────
          ▲ time 43%
                  ▲ usage 61%
────────────────────────────────────
```

Avoid two unrelated progress bars when possible.

## Acceptance criteria

A user can visually determine whether usage is ahead or behind without reading explanatory text.

---

# 13. Phase 11 — Settings

## Initial settings

Expose:

```text
refresh interval
launch at login
start minimized
history retention
pace warning threshold
pace critical threshold
notification preferences
```

Recommended default refresh:

```text
60 seconds
```

Do not require configuration for normal operation.

---

# 14. Phase 12 — Notifications

## Goal

Notify only when useful.

Possible events:

```text
pace becomes FAST
quota exceeds configured percentage
less than configured quota remains
quota resets
rate-limit data becomes unavailable
```

Avoid notifications on every refresh.

Add cooldown/de-duplication.

Notifications must be optional.

---

# 15. Phase 13 — History graph

## Goal

Show whether quota consumption is accelerating or slowing.

Chart:

```text
100% ┤
 80% ┤                       ╭── actual
 60% ┤                  ╭────╯
 40% ┤            ╭─────╯
 20% ┤      ╭─────╯
  0% ┼────────────────────────────
      start                  reset

      - - - ideal linear pace
```

Overlay:

```text
actual usage
ideal time-based usage
```

Do not use historical token counts as a substitute for server quota percentages.

---

# 16. Phase 14 — Development planning view

## Goal

Turn metrics into simple quota planning assistance.

Example:

```text
Weekly quota

Used:               61%
Window elapsed:     43%
Pace delta:        +18pp
Current rate:       1.42×
Sustainable rate:   0.68×

Status:
Usage is ahead of the even-use schedule.
```

Optional recommendation:

```text
Heavy Codex work should be reduced until the pace delta returns closer to zero.
```

Recommendations must be descriptive rather than pretending to know exact future token cost.

---

# 17. Phase 15 — Codex local plugin

## Goal

Allow Codex itself to query Codex Pace.

Do this only after desktop/CLI core functionality is stable.

Plugin layout:

```text
plugin/
├── plugin.json
├── mcp.json
└── skills/
    └── codex-pace/
        └── SKILL.md
```

Use a local stdio MCP server because the integration requires access to local Codex state.

Potential tools:

```text
get_codex_pace
get_codex_windows
get_codex_pace_history
```

All tools are read-only.

---

# 18. Phase 16 — MCP server

## Goal

Expose `pace-core` through MCP without duplicating logic.

Suggested executable:

```text
codex-pace-mcp
```

Possible tool response:

```json
{
  "windows": [
    {
      "label": "7 days",
      "usedPercent": 61,
      "elapsedPercent": 43,
      "paceDeltaPp": 18,
      "paceRatio": 1.42,
      "resetInSeconds": 273600,
      "quality": "reliable"
    }
  ]
}
```

The MCP server should communicate through stdout only for protocol output.

Write diagnostics to stderr.

---

# 19. Phase 17 — Skill

Create a focused skill:

```text
codex-pace
```

The Skill should teach Codex how to:

```text
query current pace
identify the constraining quota
explain ahead/behind status
compare windows
suggest whether heavy Codex work should continue
```

The Skill must not contain hard-coded quota assumptions.

It must trust MCP/CLI structured results.

---

# 20. Phase 18 — Windows packaging

## Goal

Produce a simple installer.

Deliverables:

```text
CodexPace.exe
installer
uninstaller
icons
version metadata
```

Consider:

```text
MSI
or
NSIS installer
```

Test:

```text
Windows 10
```

Windows 10 is the supported and required validation baseline. Develop against Windows APIs and Tauri capabilities with compatibility for other Windows releases, but do not make a separate Windows 11 test run a release gate.

---

# 21. Phase 19 — Reliability testing

Test scenarios:

```text
Codex not installed
Codex not on PATH
user logged out
network offline
backend unavailable
App Server crashes
malformed JSON
quota bucket disappears
quota bucket appears
reset changes unexpectedly
machine sleeps
timezone changes
DST changes
system clock changes
100% quota consumed
```

All timestamps should be stored internally in UTC.

Convert to local time only for display.

---

# 22. Phase 20 — Cross-platform work

After Windows is stable:

```text
macOS menu bar
Linux tray
```

Because `pace-core` and the App Server adapter are UI-independent, this should primarily affect desktop integration and packaging.

---

# 23. Version roadmap

Suggested releases:

```text
v0.1.0
CLI prototype
real quota retrieval
pace calculations

v0.2.0
Windows desktop
system tray
automatic refresh

v0.3.0
SQLite history
graphs
data-quality detection

v0.4.0
notifications
settings
planning metrics

v0.5.0
Codex local plugin
MCP integration

v1.0.0
stable Windows release
tested protocol compatibility
installer
documentation
```

---

# 24. MVP boundary

The MVP is complete when all of the following work:

```text
Codex App Server quota retrieval
dynamic quota-window discovery
usage percentage
elapsed-window percentage
reset countdown
pace delta
pace ratio
remaining sustainable pace
Windows dashboard
system tray
60-second refresh
basic error handling
```

History charts, the plugin, and Codex Cat are not required for MVP completion.

---

# 25. First implementation milestone

Codex should begin with:

```text
Phase 0
Phase 1
Phase 2
Phase 3
Phase 4
Phase 6
```

Do not begin Tauri UI work until this command works reliably:

```text
codex-pace status
```

and produces correct quota pacing information using the current authenticated Codex account.

That CLI result establishes the stable foundation for every later interface.

---

# 26. Revision scope and unchanged first stage

The existing Phase 0–20 goals and order remain in force. In particular, Phase 1 — App Server protocol spike is unchanged, and the current first implementation milestone remains exactly:

```text
Phase 0 → Phase 1 → Phase 2 → Phase 3 → Phase 4 → Phase 6
```

Do not insert Phase 5, pet contracts, Tauri pet windows, assets, or animation work into that first milestone. Later data-quality work remains necessary for the verified desktop base.

Phases describe work order; the version roadmap describes release feature summaries, not permission to postpone earlier prerequisites. PET-01 through PET-05 are separate optional identifiers, not replacements for existing phase numbers.

# 27. BASE-VERIFIED gate

Codex Cat is not an MVP blocker. Planning it now does not authorize implementing it before the base is verified.

Record BASE-VERIFIED only when:

1. The unchanged first CLI milestone is complete and verified against the installed, authenticated Codex App Server.
2. Every existing MVP-boundary item in section 24 is complete: dynamic windows, correct metrics, Dashboard, Tray, scheduled refresh, and basic errors.
3. The base quality handling has been tested for missing fields, uncertain anchors, stale observations, reset boundaries, and multiple buckets; unreliable values are not presented as authoritative.
4. Rust tests, formatting/lint checks, TypeScript checks, and the Windows desktop build pass using the repository's documented commands.
5. Windows manual checks cover Tray operation with Dashboard closed, single refresh scheduling, offline/reconnect, App Server exit, sleep/resume, and clean shutdown. Record unavailable test coverage rather than claiming it passed.
6. A baseline commit/tag identifier, test results, tested Windows/Codex versions, known limitations, and unresolved defects are recorded in docs/base-verification.md. Do not automatically commit/tag without authorization.

These checks verify the existing base and do not change the first milestone's task order. The later full reliability phase remains in place. History graphs, Plugin/MCP, full cross-platform work, pet assets, and pet code are not prerequisites for BASE-VERIFIED.

If the gate fails, continue base fixes. Do not start pet implementation to bypass protocol or core defects.

# 28. PET-01 — Shared presentation contract and state mapping

Prerequisite: recorded BASE-VERIFIED.

Tasks, in order:

1. Confirm existing PaceAnalysis/WindowViewModel fields and add the versioned read-only PresentationSnapshotV1 contract described in ARCHITECTURE.md section 33.
2. Centralize later summary selection/availability decisions in pace-core; preserve all existing formulas and classification thresholds.
3. Add backend snapshot delivery with streamId/revision, initial-state recovery, quality aging, and confirmed reset event IDs.
4. Implement pure PetPresenter mapping to UNKNOWN, UNCERTAIN, RESTING, ALARMED, CAUTIOUS, CALM, PLAYFUL, and transient RESET_CELEBRATION.
5. Keep visibility/dragging/refresh/pause flags independent from PetState.

Acceptance:

- Fixture tests cover every mapping, precedence rule, mixed-quality windows, bucket-specific blocking, unknown enums, stale snapshots, reconnect, and reset-event deduplication.
- Same core result produces consistent Dashboard/Tray/CLI/Pet values.
- PetPresenter has no numeric quota thresholds, quota arithmetic, direct adapter access, or independent window ranking.
- Existing clients remain compatible; new fields are additive/versioned.

# 29. PET-02 — Transparent floating window

Prerequisite: PET-01 accepted.

Tasks:

1. Validate transparency, window controls, DPI, and click-through capabilities on the supported Windows/Tauri combination.
2. Add one optional codex-cat window using the existing desktop backend and a static placeholder.
3. Implement drag, logical position persistence, optional topmost, show/hide, and work-area recovery.
4. Add Tray recovery actions before enabling click-through.
5. Scope Tauri capabilities and isolate pet window failures.

Acceptance:

- Pet is disabled by default and closing it does not quit monitoring.
- No second App Server client or refresh timer is created.
- Multiple monitors, DPI changes, monitor removal, sleep/resume, and lost-window recovery are tested.
- Unsupported transparency degrades to a compact window or disabled Pet without breaking the base.
- No unsolicited keyboard focus stealing occurs.

# 30. PET-03 — Animation resources and renderer

Prerequisite: PET-02 accepted.

Tasks:

1. Implement PetAssetManifestV1 validation and the renderer interface from ARCHITECTURE.md section 36.
2. Add locally bundled, licensed Codex Cat artwork for all eight states.
3. Implement non-looping reset celebration, static fallbacks, reduced motion, and hidden-window timer suspension.
4. Ensure animations cannot postpone important semantic/text updates.

Acceptance:

- Invalid manifest, missing clip, broken asset, oversized atlas, remote URL, and path traversal cases fail safely.
- Every state has a visible text label and static fallback.
- Reduced-motion mode and hidden-window behavior work; default frame cap is 15 fps.
- Quota logic is unchanged and no remote generation/service is needed at runtime.

# 31. PET-04 — Interactions and preferences

Prerequisite: PET-03 accepted.

Tasks:

1. Add hover/accessible status, primary-click Dashboard navigation, and context menu.
2. Route manual refresh through existing coalescing/backoff service.
3. Add enabled, position, scale, skinId, alwaysOnTop, clickThrough, reducedMotion, and animationEnabled preferences.
4. Provide one dynamic Tray visibility toggle, disable-click-through, and reset-position actions.
5. Document monitoring pause versus hidden Pet versus paused animation.

Acceptance:

- Hover does not poll; drag does not accidentally open Dashboard.
- Unknown/stale data never looks like fresh available quota.
- Existing Dashboard/Tray/CLI and future Plugin/MCP contracts remain available.
- Pet interactions never submit Codex jobs, switch models, or modify account quota.

# 32. PET-05 — Regression, resource checks, and optional release

Prerequisite: PET-04 accepted.

Tasks:

1. Replay representative snapshots across all presentations, including blocked/uncertain states and reset interruptions.
2. Verify pet crashes and asset failures cannot terminate monitoring or the other windows.
3. Compare CPU, memory, and wakeups with Pet off, visible/animated, reduced-motion, and hidden; document reference hardware and measured results.
4. Run a one-hour desktop session and repeated show/hide/reconnect cycles to check resource leaks and duplicate subscriptions.
5. Validate Windows 10 packaging and optional asset inclusion; keep implementation compatible with other Windows releases and document any untested version explicitly. A separate Windows 11 test run is not required.
6. Update docs/pet.md, screenshots, recovery instructions, and release notes.

Acceptance:

- Base regression checks pass with Pet both disabled and enabled.
- Hidden/static Pet has no continuous animation loop, and show/hide cycles do not accumulate windows/listeners/processes.
- Tests and manual evidence support the claimed platform coverage.
- Pet can be disabled or removed without removing the base product.
- Ship as an optional post-MVP release; do not relabel the unfinished base as complete because the pet works.

# 33. Cross-document invariants

AGENTS.md defines agent boundaries; ARCHITECTURE.md defines PresentationSnapshotV1, PetState, the window and asset interfaces; this file defines BASE-VERIFIED and PET-01 through PET-05.

All three must preserve: unchanged first milestone, one shared pace-core, no pet-side quota algorithm, existing Dashboard/Tray/CLI/Plugin/MCP architecture, and no pet dependency in MVP completion.

# 34. Implementation progress — 2026-10-05

The first implementation milestone remains exactly Phase 0 → Phase 1 → Phase 2 → Phase 3 → Phase 4 → Phase 6. Phase 0 and Phase 1 assets were retained and reused. Current-cycle implementation completes Phase 2 (reusable App Server adapter), Phase 3 (normalized dynamic quota windows), Phase 4 (deterministic pace engine), and Phase 6 (CLI MVP). The PATH `pace-probe` remains available.

Validation in this cycle: Rust formatting, Clippy with warnings denied, workspace check, and workspace tests passed; TypeScript typecheck and ESLint passed. The currently authenticated account was read successfully through both Codex CLI 0.142.5 from PATH and desktop Codex 0.160.0 by explicit executable path. Both produced valid CLI JSON from `rateLimitsByLimitId`; one `codex` limit with `primary` and `secondary` windows at observed durations 300 and 10080 minutes was returned. These values describe this observed account response only. Sanitized fixtures separately cover multiple limit IDs, arbitrary slots/durations, optional omissions, new/legacy precedence, and unknown fields.

At the time of this 2026-10-05 record, `status` and `refresh` each performed one live App Server read and did not use caching, background monitoring, or history storage. `doctor` performed a temporary SQLite write/read check only when the `sqlite3` executable was available. Persistent history remains Phase 7. Phase 5 was not yet implemented then. Dashboard, Tray, scheduled refresh, and all pet tasks remain future work. This CLI milestone does not satisfy MVP section 24 or BASE-VERIFIED section 27, and does not authorize PET-01.

# 35. Implementation progress — 2026-10-08

Phase 5 is implemented in `pace-core` as deterministic analysis over a current snapshot, caller-supplied earlier snapshots, injected current time, and configurable thresholds. It emits quality states and sanitized events for bucket changes, duration changes, reset-anchor changes, probable resets, and stale observations. Repeated sliding anchors require three observations and suppress pace-derived metrics; invalid inputs retain explicit unavailable reasons and do not turn unknown values into zero. Fixture-style unit tests cover these cases and formula boundaries.

The Phase 6 CLI includes current analysis quality and events in its JSON/human output. At that point the CLI supplied no earlier snapshots; cross-snapshot detection was available to library callers but was not active between CLI invocations. Phase 7 was still pending. This work did not satisfy BASE-VERIFIED or authorize pet implementation.

Verification on 2026-10-08: `cargo fmt --all`, offline workspace Clippy with `-D warnings`, `cargo check --workspace --offline`, `cargo test --workspace --offline` (24 tests passed), UI TypeScript typecheck, and UI ESLint all passed. A fresh authenticated PATH CLI run returned valid schema-version-1 JSON from `codex-cli 0.142.5`, source `byLimitId`, two quota windows, both `RELIABLE`, and no events. The values themselves were not copied into documentation. Desktop Codex 0.160.0 was not re-run for this Phase 5-only change; its prior Phase 6 verification remains the last evidence for that executable.

# 36. Implementation progress — 2026-10-09

Phase 7 is implemented in `pace-storage`: versioned schema migration, transactional sanitized snapshot writes, idempotent `(captured_at, limit_id, window_slot)` upserts, paged-by-snapshot history reads, and configurable retention with a 90-day default. The store persists quota fields and data quality only; it does not persist account identity, ordinary-usage permission, model slug, credentials, or raw protocol responses. The desktop refresh service now writes and reads this store; the CLI remains stateless.

Phase 7 tests cover migration and reopen persistence, duplicate writes, multiple windows under one snapshot query limit, retention cleanup, optional fields, and input/timestamp validation. Phase 8 Tauri 2/React desktop shell, live status commands, history-backed quality analysis, and shared-scale usage/time cards are implemented. Phase 9 adds the Windows tray menu, periodic refresh, close-to-tray behavior, refresh coalescing, pause/resume, tooltip summary, and quit. A real desktop process connected to the authenticated App Server and wrote local SQLite history. Rust status mapping has a test proving its values come directly from `pace-core`.

Phase 9 manual interaction acceptance is not yet recorded: this environment did not provide native window/tray automation, so close-to-tray, tray click/menu interaction, and extended hidden-window operation have not been manually exercised. The running development build and SQLite sample insertion are evidence of startup and polling only. BASE-VERIFIED remains unmet.

# 37. Implementation progress — 2026-10-09 continuation

Phase 11 settings are now persisted under the desktop app-data directory and drive refresh scheduling, startup behavior, local history retention, and core classification thresholds. Settings validation rejects unsupported ranges; changes to the refresh interval take effect without restarting the monitor. Phase 12 adds optional desktop notifications for transitions into FAST, newly observed confirmed reset events, and the first quota-data failure. Notifications default off, suppress bootstrap replay, de-duplicate events, and apply a 15-minute per-event/window cooldown. Notification state remains in memory and no notification content contains quota/account response data.

Phase 13 adds per-window SQLite history charts. The backend supplies historical elapsed progress from `pace-core` and reads stored quality; uncertain/unreliable rows keep their usage visible but do not produce an ideal-pace point. The UI only maps supplied points to SVG coordinates. Phase 14 surfaces the core's sustainable remaining rate, linear projected use, classification, and explanatory text without reproducing numeric classification thresholds in TypeScript.

Phase 16 adds the `codex-pace-mcp` stdio server with three read-only tools (`get_codex_pace`, `get_codex_windows`, `get_codex_pace_history`). It uses the shared App Server adapter and pace-core calculations. The official `rmcp` Rust SDK served both the 2025-11-25 initialize lifecycle and 2026-07-28 discovery lifecycle in local protocol smoke checks. A live current-pace call to the authenticated account returned successfully; output was summarized in memory and no account quota values were recorded. Phase 15/17 package files include a local plugin manifest/configuration and the `codex-pace` skill. Plugin marketplace activation and host-level installed-plugin testing remain unverified; MCP direct stdio testing is separate evidence.

Phase 18 now builds a Windows x64 NSIS installer and release executable. `tauri build --bundles nsis` completed successfully, and the release executable started, connected to the current Codex account, and created/updated sanitized local SQLite history. The installer itself was not run, so installed-app toast behavior, uninstall behavior, and Windows 10/11 compatibility remain unverified. The package was unsigned.

Verification on this continuation: `cargo fmt --all`, `cargo check --workspace`, `cargo test --workspace` (31 tests passed), `cargo clippy --workspace --all-targets -- -D warnings`, UI typecheck, ESLint, Vite production build, release executable startup, NSIS bundle build, plugin JSON parsing, and both MCP lifecycle smoke checks. One earlier workspace check caught a non-Send SQLite guard held across an async settings update; the guard was scoped and the full check/test/lint run then passed.

BASE-VERIFIED is still not recorded. Required manual checks remain: tray menu/click and close-to-tray while monitoring, single scheduler behavior during pause/resume, offline/reconnect, App Server exit, sleep/resume, clean shutdown, and notification delivery from an installed app. Windows 10 has not been tested. Phase 19 is therefore only partly verified, and Phase 20 cross-platform builds/tests have not started because the Windows base has not yet passed its stability gate. PET-01 through PET-05 remain blocked by the explicit BASE-VERIFIED prerequisite; no pet code or assets were added. The development plan is not complete.

The desktop now also reports background refresh failures to the dashboard and tray, while retaining the last successful status with an explicit warning that it may be stale. A successful refresh clears the warning. This UI event path passed the final Rust and frontend checks; OS notification delivery and manual tray interaction still require the acceptance steps above.

# 38. Reliability follow-up — 2026-10-09

A reliability review found that SQLite history read/write failures previously caused the desktop refresh to discard an otherwise successful live App Server response. Refresh now analyzes the current snapshot without historical context when history cannot be read, logs snapshot write failures, and still publishes the live quota status. Periodic refresh now applies capped exponential retry delays after consecutive failures, resets the delay after success or an interval setting change, and uses the configured interval while paused. A unit test covers retry growth and the supported upper bound.

The CLI doctor now validates SQLite with the bundled `pace-storage` crate through a temporary database instead of requiring a separate `sqlite3` executable; its test confirms create/write/read and cleanup. Current-cycle Rust format/check/test/Clippy checks pass with 33 workspace tests. The authenticated release CLI was run against PATH `codex-cli 0.142.5` and the desktop-bundled `codex-cli 0.160.0`; each returned valid schema-version-1 JSON with two windows. No quota values were printed or recorded. After the reliability changes, the release desktop executable rebuilt and remained active during a startup smoke check, and the x64 NSIS installer rebuilt successfully. These checks do not replace the required native Windows manual scenarios: Phase 19 remains incomplete, Phase 20 remains gated on Windows stability, and BASE-VERIFIED and all PET prerequisites remain unmet.

# 39. User-run CLI acceptance — 2026-10-09

The user ran the release CLI against authenticated PATH Codex 0.142.5 and confirmed `status`, `status --json`, `refresh`, and `doctor` completed successfully. The observed launch method was `codex app-server --stdio`; JSON used schema version 1 and source `byLimitId`, with two dynamically returned windows. The optional `ordinaryUsageAllowed` field was absent, and doctor reported account availability as not verified rather than inferring a blocked or exhausted account. Raw quota percentages and reset timestamps are not recorded. Desktop tray/lifecycle manual acceptance remains outstanding, so BASE-VERIFIED is not met and Phase 19 remains incomplete.


# 40. Desktop display localization — 2026-10-09

The desktop Dashboard, Settings, tray menu/tooltips, notifications, status labels, and user-facing error summaries now support Simplified Chinese and English. New settings and legacy settings files without a language field use Simplified Chinese by default; the selected language is persisted with the existing settings. The Settings selector changes the language and saves it without restarting the app. Technical error details remain available for diagnosis. CLI human-readable output remains English, and the JSON schema, protocol data, quota values, and classification enums are unchanged.

Verification for this change: formatting, all workspace tests (34 passed), workspace check, Clippy with warnings denied, UI TypeScript typecheck, ESLint, Vite production build, and Windows x64 NSIS bundle build passed. Manual interaction with the native language selector, tray, and delivered OS notifications has not been performed in this environment; Phase 19 remains incomplete, BASE-VERIFIED remains unmet, and Phase 20 and all pet tasks remain gated. The development plan is not complete.

# 41. Time progress and Windows release startup — 2026-10-09

The time-progress formula is `start = resetsAt - duration`, then `elapsed = clamp((now - start) / duration, 0, 1)`. A reliability suppression path previously cleared `elapsedFraction` together with pace metrics when data was stale, a reset anchor was uncertain, or the backend changed a bucket. It now retains valid elapsed-time progress while continuing to suppress the pace comparison, ratios, projection, and classification. Missing/invalid duration or reset time and invalid window boundaries still produce an unavailable result. Boundary tests cover elapsed progress retained under stale and uncertain quality states.

The Windows release desktop executable now uses the GUI PE subsystem, preventing a console window from opening; debug builds retain their console behavior. Verification: workspace format, 34 Rust tests, workspace check, Clippy with warnings denied, NSIS release build, executable startup smoke, and PE subsystem inspection (value 2, Windows GUI). This does not complete Phase 19 manual desktop acceptance or BASE-VERIFIED; Phase 20 and pet work remain gated.

# 42. Windows child-process console suppression — 2026-10-09

The Tauri executable already used the Windows GUI subsystem, but each live refresh also launched Codex CLI commands (`--version`, `app-server --help`, and the stdio App Server) without `CREATE_NO_WINDOW`. On Windows this could flash a console for the short-lived child even though the desktop parent had no console. All direct executable and `.cmd`/`.bat` launch paths in the shared App Server adapter now set `CREATE_NO_WINDOW`, covering startup and subsequent refreshes while retaining piped protocol stdout and drained stderr. The separate user-invoked CLI remains a console application.

The change requires a rebuilt desktop executable/installer. A Windows child-process test invokes both direct executable and `.cmd` launch paths, then checks from inside the child that `GetConsoleWindow()` returns zero; both pass. The user's installed desktop workflow still needs confirmation. Workspace format, 36 Rust tests, workspace check, Clippy with warnings denied, and the x64 NSIS build pass. The BASE-VERIFIED manual checklist remains incomplete; no PetState, assets, or pet runtime code has been added because PET-01 still requires recorded BASE-VERIFIED.

# 43. Refresh console flash follow-up and BASE acceptance — 2026-10-09

The user confirmed that the prior build still flashed a console on refresh. Re-inspection found a separate unhidden Windows child: `where.exe codex`, invoked by `CodexLocator` for every connection. It now uses `CREATE_NO_WINDOW` as do the Codex executable/script and App Server child paths. The prior EXE/`.cmd` child test passes; authenticated PATH `pace-probe` also completed a real App Server read with all probe output discarded. The x64 NSIS installer was rebuilt in the standard `target/release` directory. User confirmation that startup and refresh no longer flash is still pending.

Created `docs/base-verification.md` to collect Windows environment/version details, automated evidence, and each manual acceptance result. Current OS is Windows 10 Enterprise LTSC build 19044. The required tray, scheduler, network/App Server recovery, sleep/resume, shutdown, and installed-notification checks remain pending. BASE-VERIFIED is not recorded and PET-01 implementation has not begun; the gate in section 27 remains active.

# 44. User-reported Windows acceptance — 2026-10-09

The user installed the latest NSIS candidate and reported that startup and refresh no longer flash a console; “the other functions work normally” was given in response to the full manual acceptance checklist, so the tray, single scheduler, offline/reconnect, App Server exit/recovery, sleep/resume, clean shutdown, and installed notification rows are recorded as user-reported PASS in `docs/base-verification.md`. This is user acceptance evidence, not an independently observed UI test.

Automated and live evidence for the candidate is also recorded there. BASE-VERIFIED is still not declared because the exact accepted source needs a baseline commit/tag and the worktree contains uncommitted changes. PET-01 has not started pending that required source-baseline identifier.

# 45. Phase 20 cross-platform build groundwork — 2026-10-09

Initial groundwork briefly added multi-platform CI/package targets and generated ICNS/PNG assets. After the user deferred macOS/Linux, those CI and packaging changes were withdrawn; Phase 20 remains deferred. A local cross-target check of `pace-core` and `codex-app-server` had passed for Linux and macOS, but no desktop package or runtime behavior was claimed as verified. Windows remains the active platform scope.

# 46. Windows reliability follow-up — 2026-10-09

The CLI human-readable report no longer substitutes `0.0pp` when pace delta is unavailable. It now reports the analysis reason or quality; pace ratio only says “window just started” when the data is reliable and elapsed time is below its configured threshold. Windows fake-App-Server integration coverage exercises a successful initialize/read/shutdown lifecycle, unauthenticated RPC, malformed initialization JSON, exit before initialization, and exit immediately after initialization. A deterministic system-clock rollback test now confirms future snapshots are marked stale and suppress authoritative pace metrics; the 100% usage case also asserts FAST classification and projection. Verification passed: workspace format, Clippy with warnings denied, check, and 39 tests; UI typecheck/lint/build; local Windows-only `actionlint`; Windows x64 NSIS build; and live authenticated PATH probe and CLI JSON schema checks, with raw responses discarded. Windows CI now also builds the x64 NSIS installer. The user-reported installed-app checklist remains PASS. Timezone/DST are not used in the current epoch-seconds calculations or countdown display. BASE-VERIFIED still needs the exact source baseline identifier; Phase 19/Windows release verification and the development plan remain incomplete.

# 47. Windows candidate rebuild — 2026-10-09

Re-ran the full local Windows validation after the Windows-only CI packaging change: `cargo fmt --all -- --check`, Clippy with warnings denied, all 39 workspace tests, `cargo check --workspace`, UI typecheck/lint/build, and local `actionlint` all passed. Rebuilt the Windows x64 NSIS installer at `target/release/bundle/nsis/Codex Pace_0.1.0_x64-setup.exe` and re-ran the authenticated release CLI; `status --json` returned schema version 1 and two windows, with all quota values discarded. The exact executable and installer hashes are recorded in `docs/base-verification.md`. The installed app was not reinstalled or independently UI-tested in this pass, and no remote CI run occurred. Windows 10/11 compatibility therefore remains limited to Windows 10 local evidence, the user's reported installed-app acceptance, and local build/test evidence. Phase 19 and the development plan are not complete; BASE-VERIFIED still requires the exact accepted source commit/tag, and this worktree remains dirty. macOS/Linux remain deferred by user request; pet work remains gated and untouched.

# 48. Phase 19 Windows acceptance and source baseline — 2026-10-09

Recorded the exact Windows candidate source baseline as commit `4af61fcf55e5cbea76d1389a5a88dcef834eca21`. Phase 19 fault and boundary scenarios are covered by the 39-test Windows workspace run and the user's reported installed-app acceptance for tray operation, pause/resume, offline/reconnect, App Server recovery, sleep/resume, shutdown, notifications, and console-free refresh. The authenticated PATH Codex 0.142.5 live release CLI check passed with a valid schema-version-1 response containing two windows; output quota values were discarded. On this evidence, Phase 19 and BASE-VERIFIED are recorded as accepted for the Windows 10 x64 candidate. Windows 10 is the required validation baseline; Windows 11 is not a required test target, while implementation should remain compatible with newer Windows releases. The NSIS bundle was built but not installed in this pass. A live timezone/DST transition was not simulated; pace math uses epoch seconds and local time conversion is limited to the UI's update-time label. The installer is unsigned and remote CI was not run. macOS/Linux remain deferred. PET-01 is eligible under the gate.

# 49. PET-01 shared presentation contract — 2026-10-10

PET-01 is implemented for the Windows 10 desktop base. `pace-core` now serializes `PresentationSnapshotV1`, computes the shared summary and stable window IDs, ranks reliable quota windows with deterministic tie-breakers, and emits stable IDs only for confirmed reset events. A missing `ordinaryUsageAllowed` field does not imply blocked/exhausted; account-wide blocking requires an explicit fresh false value, while 100% consumption is labeled against the selected window. Uncertain/stale data suppresses summary classification.

The Tauri backend exposes `get_presentation_snapshot` and publishes full `presentation-updated` snapshots with a process stream ID, monotonic revision, connection/refresh/pause flags, and time-aged core analysis. The existing tray now uses the same `pace-core` window ranking. The UI adds a pure `PetPresenter` and a subscribe-before-bootstrap client that rejects old revisions, re-bootstraps a new stream from its full snapshot, suppresses bootstrap reset celebrations, and deduplicates reset event IDs. These service/presentation flags remain separate from PetState. No floating window, animation loop, artwork, or pet settings were added; those belong to PET-02 onward.

Verification passed on Windows 10: Rust formatting, Clippy with warnings denied, all 45 workspace tests, workspace check, UI TypeScript typecheck, ESLint, 10 presentation tests, Vite production build, `actionlint`, and Windows x64 NSIS build. Windows 10 is the required target; Windows 11 testing is intentionally omitted, with compatibility retained as an implementation goal. macOS/Linux remain deferred. PET-01 is complete; PET-02 is the next pet task.

# 50. PET-02 Windows floating placeholder — 2026-10-10

Implemented an on-demand `codex-cat` Tauri webview in the shared desktop process. The tray can show it or reset its position. It starts hidden, is borderless/transparent/topmost/skip-taskbar, does not take keyboard focus, and closing it hides it without quitting monitoring. Topmost currently applies over all applications, not only Codex. The window subscribes to the shared presentation stream and displays the semantic state and selected window usage; it does not calculate quota metrics or create another refresh loop. Logical position, scale factor, and monitor name are saved locally; restoration chooses the saved monitor where available and clamps the window to its work area, falling back to an available monitor when the saved one is gone. Window creation failures are isolated from the base app.

The safe work-area clamp has unit coverage for negative monitor origins and undersized work areas. Windows 10 compilation and NSIS packaging passed, along with Rust and UI checks. PET-02 acceptance remains open pending interactive Windows 10 checks for transparency appearance, drag behavior, multi-monitor and DPI changes, monitor removal, sleep/resume, close/hide/show, and position recovery after restart. Windows 11 is not required; other Windows versions remain a compatibility goal.

# 51. PET-03 transparent animation artwork — 2026-10-10

Implemented a local versioned animation manifest and React sprite renderer in the optional Codex Cat window. `Pace` uses a bundled 1536 × 2288 RGBA v2 atlas with 8 × 11 cells, a transparent still fallback, text labels, semantic-state clip mapping, one-shot reset celebration, and reduced-motion/hidden-window animation handling. The renderer uses the shared presentation snapshot and does not calculate or rank quota windows. The temporary rose-pink generation background was removed. Three low-alpha magenta fringe pixels were locally decontaminated while preserving their alpha. Revalidation reports no chroma leaks/fringes, no warnings, and the Pets API structural preflight passes.

The manifest validation rejects malformed top-level/state/clip structures, unknown state references, out-of-bounds dimensions and rows, invalid timing/anchors, non-local paths, and looping reset celebration. UI typecheck, lint, and Vite build passed. The user reviewed and approved the complete transparent animation; Pets upload/create/select then succeeded, and list-pets verified `Pace` as the active custom ChatGPT Work pet. This does not select Codex Desktop's separate mini-pet setting, which the available Pets API does not control. The Windows release executable and NSIS installer build passed. PET-03 still needs native Windows 10 runtime acceptance and reduced-motion/resource behavior checks; PET-02's interactive acceptance is also open. PET-04 and PET-05 are not complete. The native Codex Pace skin remains optional and does not change BASE-VERIFIED or base milestone status.

# 52. PET-04 visibility and activity integration investigation — 2026-10-10

The Codex Pace pet canvas is now transparent, and the Tray has one visibility item whose label changes between Show and Hide based on actual window visibility. Window-close and reset-position actions also refresh the label. The animation, usage/status text, and native Tauri transparent window remain unchanged.

Current Codex Desktop task mirroring remains unimplemented. The installed Codex 0.160.0 App Server accepted `thread/list`; the local read returned stored threads as `notLoaded`, and filtering `sourceKinds: ["appServer"]` returned no threads. App Server status events apply to threads loaded on that server connection, so this separate Codex Pace process has no verified live view of the Desktop's selected/running task. Do not label the newest history item as the current task or inspect Codex Desktop UI/private internals. Resume this item only if a supported Desktop-to-companion activity interface becomes available.

### Codex Cat task display and readable transparent overlay (2026-10-10)

Updated the pet to render its labels in a compact dark translucent information card while leaving the webview and artwork area transparent. Added optional task title/activity display through Codex's documented lifecycle hooks. Settings can install asynchronous local command hooks while preserving existing `hooks.json` entries. The hook keeps only a redacted, 96-character first line plus activity state and timestamp in a local CodexPace state file; no transcript, session ID, credentials, or network transmission is used. Codex's `/hooks` review/trust remains required and is never bypassed. The App Server remains the quota source and task hooks do not change pace or pet semantic state. Multi-session activity shares a last-event-wins state file. Formatting, Rust check/Clippy, UI typecheck/lint/build pass; tests and interactive Windows UI/task-hook acceptance were not run in this update.

Follow-up diagnosis found frequent refresh samples (including intervals below the 15-second anchor tolerance) with an unchanged `resetsAt`. The old sliding-anchor detector treated zero reset movement as matching these short sample deltas, marking windows `AnchorUncertain` indefinitely. It now requires reset time to advance as well as track sample time. The live CLI read returned reliable analysis for both windows. The local Codex Pace hook was initially absent; this update installed its script and added seven asynchronous event handlers to the user's `hooks.json` while preserving existing entries. It remains contingent on reviewing/trusting the changed hook definitions in Codex `/hooks`. Rust formatting, check, Clippy and Windows NSIS packaging passed; no tests or interactive desktop/hook acceptance were run.

Verification for this change: Rust formatting, workspace check, Clippy with warnings denied, UI typecheck, ESLint, Vite build, and Windows x64 NSIS packaging passed. Native transparency appearance and menu interaction still need user acceptance on Windows 10. PET-04 and PET-05 remain incomplete; pet work remains optional and does not alter BASE-VERIFIED.

The Codex Desktop Hooks settings reported that `SessionEnd` was configured as asynchronous even though Codex always runs that event synchronously. Removed its `async` property from the installed user hook config and from future Codex Pace hook installation; retained a 3-second timeout for `SessionEnd` and `Interrupt`. Rust formatting, workspace check, Clippy, and a fresh NSIS build passed. The settings warning should be rechecked after Codex Desktop reloads its hook configuration.

### Version 0.1.1 — 2026-10-11

The Windows desktop update is versioned 0.1.1 so the running build can be distinguished from earlier 0.1.0 builds. Rust, Tauri, frontend package metadata, About display, and current installer references are synchronized. Future delivered updates increment the semantic version, using a patch increment by default. Historical verification entries retain the version and artifact names used at the time.

### Version 0.1.2 — 2026-10-11

Rechecked the pet task bridge after the task display remained empty. The installed hooks referenced the expected script, but the task state file did not exist. Windows PowerShell 5.1 could not parse the script because it contained a non-ASCII ellipsis while being installed as UTF-8 without a BOM; the script's quiet catch had concealed the parse failure. The script now stays ASCII-only, and desktop startup refreshes the script file only if the user's existing hooks already reference it. `hooks.json` is not modified by this refresh. Validation: Windows PowerShell 5.1 syntax parsing and an isolated synthetic `UserPromptSubmit` hook invocation both passed; Rust workspace check, UI typecheck/lint/build, and Windows x64 packaging passed. Actual Codex Desktop hook execution and visible task acceptance still require a new task after installing this build and approving the hooks in `/hooks`.

### Version 0.1.3 — 2026-10-11

Fixed Chinese task-title decoding by setting Windows PowerShell 5.1 redirected stdin to UTF-8. Task activity now selects the existing work/review/idle/failed clips separately from quota-derived semantic state. Added a saved pet-animation toggle, enabled by default, that may override Windows reduced-motion for the pet sprite only. Validation includes PowerShell 5.1 UTF-8 input, task-clip mapping, Rust checks/tests, frontend checks, and Windows x64 packaging. Actual visual acceptance remains pending.

### Version 0.1.4 — 2026-10-11

Expanded task and quota-state animation selection to rotate through compatible existing atlas actions about every 14 seconds. Reduced sprite playback from 5.5–8.3 FPS to 3–3.5 FPS, while keeping reset celebration a one-shot and resting idle. Disabling the saved animation preference now pauses sprite movement. The visual change does not alter semantic pet states or quota calculations. Verification: 12 UI tests; TypeScript, ESLint, Vite production build, Rust format/check/test (46 tests), and Clippy passed. Windows x64 NSIS packaging produced `target/release/bundle/nsis/Codex Pace_0.1.4_x64-setup.exe`. Live visual timing still needs confirmation in the installed pet window.

### Version 0.1.5 — 2026-10-12

Fixed task-title corruption in Windows PowerShell 5.1 by reading the no-BOM state file with explicit UTF-8. State files now carry a schema version, and the app hides legacy titles until a new hook event refreshes them rather than displaying possibly corrupted text. Synthetic consecutive-event and legacy-state checks passed under Windows PowerShell 5.1. Rust adds parser and PowerShell integration tests. Verification: Rust workspace check, format, Clippy, and 48 tests passed; UI has 12 passing tests, TypeScript, ESLint, and Vite build passed. Windows x64 NSIS packaging produced `target/release/bundle/nsis/Codex Pace_0.1.5_x64-setup.exe`.

### Version 0.1.6 — 2026-10-12

Configured a Tauri 2.12.1-pinned NSIS template to upgrade current-user NSIS installations in place without invoking the old uninstaller. The install directory is restored from Tauri's existing registration; only WiX migration retains its uninstall step. The bundle identifier is stable and the current-user installation mode is explicit. Rust format, workspace check, all workspace tests, and Clippy passed; UI tests, TypeScript, ESLint, Vite production build, and x64 NSIS packaging passed. The generated installer script contains the in-place upgrade guard. An end-to-end upgrade against an already-installed copy was not run. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.6_x64-setup.exe`.

### Version 0.1.7 — 2026-10-14

The task hook now keeps up to 16 fresh Codex session activities independently, serializes concurrent writes, and removes a session on `SessionEnd`. Raw session IDs are not stored. The floating pet rotates task titles and statuses every eight seconds when there is more than one task; one task retains the prior presentation. Verification: all Rust workspace tests (49), format, workspace check, Clippy with warnings denied, UI tests (13), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Windows PowerShell 5.1 integration verified two sessions, Chinese text, single-session removal, legacy migration, and raw session IDs absent from persisted state. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.7_x64-setup.exe`.

### Version 0.1.8 — 2026-10-14

The pet now displays every quota window in the current presentation snapshot rather than only the selected summary window. Labels use each window's actual duration (for example, 5 hours and 1 week), and usage percentages are shown alongside the limit name/ID. Dynamic and missing durations remain safe. Verification: Rust workspace check, all 49 Rust tests, Clippy with warnings denied, format, UI tests (14), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.8_x64-setup.exe`.

### Version 0.1.9 — 2026-10-14

Task display now prioritizes sessions with a non-empty task title during rotation. Empty-title SessionStart records no longer make a visible task appear to disappear; if there are no titled tasks yet, the pet still shows the latest available activity status. Verification: Rust workspace check, all 49 Rust tests, Clippy with warnings denied, format, UI tests (15), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.9_x64-setup.exe`.

### Version 0.1.10 — 2026-10-14

Saving settings now closes the settings panel after the backend confirms the update. Failed saves keep the panel open and show the existing error message. Verification: Rust format, check, all 49 tests, Clippy with warnings denied, UI tests (15), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.10_x64-setup.exe`.

### Version 0.1.11 — 2026-10-14

Pet task activity now includes the project name derived from the Codex hook working directory (Git root name when available, otherwise the working-directory leaf). The state stores the project name only, never the full path. The pet displays it alongside the task title when available. Verification: Rust format, workspace check, all 49 tests including Windows PowerShell hook integration, Clippy with warnings denied, UI tests (15), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.11_x64-setup.exe`.

### Version 0.1.12 — 2026-10-15

Expanded the floating pet window from 190×280 to 230×360 logical pixels and increased task-title display from two to five lines so more project/task/quota information remains visible. Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (15), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.12_x64-setup.exe`.

### Version 0.1.13 — 2026-10-22

Each pet quota row now displays both usage and elapsed-time percentages using `analysis.elapsedFraction` from the pace-core presentation snapshot. Missing/invalid progress remains explicitly unavailable, not 0%. Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (16), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.13_x64-setup.exe`.

### Version 0.1.14 — 2026-10-23

Widened the pet window to 340×360 logical pixels (minimum 300×300) to reduce wrapping in quota information rows. Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (16), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.14_x64-setup.exe`.

### Version 0.1.15 — 2026-10-24

The pet window now measures its content and grows vertically beyond the 360-pixel default as needed, bounded by the available screen height. At the display limit the content becomes scrollable, and safe alignment prevents the top of oversized content from being clipped. Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (17), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.15_x64-setup.exe`.

### Version 0.1.16 — 2026-10-29

The main dashboard shows the project for the most recently updated active task and lists active sessions only from that project. Running and input-needed sessions are considered active; ready and interrupted sessions are omitted. Session state refreshes from the existing local hook store every 1.5 seconds. Verification: Rust format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (19), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.16_x64-setup.exe`.

### Version 0.1.17 — 2026-10-29

The main dashboard now lists every currently running or input-needed Codex session, grouped by project and ordered by recent activity. Sessions without a project name remain visible under an unnamed-project group; ready and interrupted sessions are omitted. UI tests (19), TypeScript, ESLint, Vite production build, Rust formatting, workspace check, all 49 Rust tests, Clippy with warnings denied, and graphify update passed. Windows NSIS packaging is being verified for this version.
### Version 0.1.18 — 2026-10-29

The active-session dashboard now shows a session name derived from the first submitted prompt, the current prompt title when it differs, and the latest assistant reply captured by Codex's `Stop` hook. Only a credential-redacted excerpt of up to 400 characters is stored locally; a new turn keeps the last completed reply until another reply arrives. The hook-provided `last_assistant_message` field is used instead of parsing the unstable transcript format. Windows PowerShell hook integration, Rust parsing, UI tests (19), TypeScript, ESLint, Vite production build, workspace check, all 49 Rust tests, Clippy with warnings denied, and formatting passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.18_x64-setup.exe`.
### Version 0.1.19 — 2026-10-29

Active-session cards use Codex's own local thread title (`name`, falling back to its stored `title`) and show the latest user question plus latest assistant reply. The installed Codex App Server returned an empty `thread/list` on this machine even though its state database contained active Codex threads, so the desktop reads only `id`, `name`, and `title` from the newest local `state_*.sqlite` database in read-only mode. Hook session IDs stay SHA-256 hashed for matching; prompt and reply excerpts remain locally stored and credential-redacted (up to 800 and 400 characters). A live check matched all four current active hook sessions to Codex titles without printing title or message content. Verification: format, offline workspace check, Clippy with warnings denied, all 51 Rust tests (one live test separately passed; one ignored), 19 UI tests, TypeScript, ESLint, Vite production build, and graph update passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.19_x64-setup.exe` (SHA-256 `ADE5912EDBBBA75E7FB40FC1EEE909DA7A1E116C098A5A1A123FF91316E5333B`).

### Version 0.1.20 — 2026-10-30

When Codex sends no new prompt or reply, the task hook now keeps the last non-empty question and reply for that session. `SessionStart` no longer erases those values or the task title, and empty `UserPromptSubmit` fields do not overwrite the last known text. Verification: formatting, offline workspace check, Clippy with warnings denied, all 51 Rust tests (one unrelated live title test ignored), 19 UI tests, TypeScript, ESLint, Vite production build, and `git diff --check` passed. The PowerShell 5.1 hook integration test specifically verified preservation across `SessionStart` and an empty prompt event. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.20_x64-setup.exe` (SHA-256 `395753D86C2DE9FE131A3094EB9605A2C1058220DAAA8FB1A71B0673761F7B03`).

### Version 0.1.21 — 2026-10-30

When task-hook prompt or reply fields are empty, the dashboard now resolves the matching local Codex thread by its hashed ID and asks the Codex Desktop App Server for its turns. It uses the latest user message and latest `final_answer`, redacts credential-shaped text, and keeps those fallback excerpts only in memory. Desktop App Server live verification matched three active hook sessions and returned both message types for all three. Verification: format, offline workspace check, Clippy with warnings denied, all 52 Rust tests (two live tests ignored by default; the thread-read live test was run separately), 19 UI tests, TypeScript, ESLint, Vite production build, graph update, and `git diff --check` passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.21_x64-setup.exe` (SHA-256 `DC03BD1F419DAF6AE9AD4D1CF618B36B2B3BB1C6932223A2595C867334CCBF96`).

### Version 0.1.22 — 2026-11-07

Version 0.1.22 reduced the transparent pet window's default width from 340 to 260 logical pixels and changed its height from a 360-pixel default / 300-pixel minimum to content-driven sizing with a 180-pixel minimum. It also inadvertently reduced the animation cell to 86.4×93.6 logical pixels. Its checks passed and its Windows x64 package was `target/release/bundle/nsis/Codex Pace_0.1.22_x64-setup.exe` (6,915,974 bytes; SHA-256 `BF0B1DB7719EB6D0E5FB7A6152A170AA93EE13145C29B4EB711F5F615438D0F7`). Version 0.1.23 restores the sprite to 108×117 logical pixels while retaining compact window sizing.

### Version 0.1.23 — 2026-11-07

Corrected the pet-size regression in 0.1.22: both animated and still cat rendering use the original 108×117 logical pixels, while the reduced transparent window remains 260 pixels wide and content-sized. Added a UI regression check for the retained sprite dimensions. Verification passed: `cargo fmt --all -- --check`, `cargo check --workspace --offline`, `cargo test --workspace --offline` (52 passed, 2 local-state live tests ignored), `cargo clippy --workspace --all-targets --offline -- -D warnings`, UI tests (20), TypeScript, ESLint, Vite production build, Graphify update, and `git diff --check`. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.23_x64-setup.exe` (6,916,605 bytes; SHA-256 `1B901C94973CD309F3F91E495E9D7F5F146AB9ADF7E012C334B55243A2892511`). This replaces the 0.1.22 installer for the correction; manual installed-window confirmation remains pending.

### Version 0.1.24 — 2026-11-07

Changed the pet window to fit the full measured content height. Removed the available-screen-height cap and inner scrolling so task and quota information is visible by expanding the window; the cat remains at 108×117 logical pixels and window width remains 260. Added a test proving content beyond the former height limit is not truncated. Verification passed: `cargo fmt --all -- --check`, `cargo check --workspace --offline`, `cargo test --workspace --offline` (52 passed, 2 local-state live tests ignored), `cargo clippy --workspace --all-targets --offline -- -D warnings`, UI tests (20), TypeScript, ESLint, Vite production build, Graphify update, and `git diff --check`. Windows x64 NSIS packaging succeeded at `target/release/bundle/nsis/Codex Pace_0.1.24_x64-setup.exe` (6,915,665 bytes; SHA-256 `FF2DDC1C93BB1B80A99E89A17A4A429455E9E23AC4BDD4C398D9F9294697C3A0`). Manual installed-window confirmation remains pending.

### Version 0.1.25 — 2026-11-20

The desktop status now carries the sanitized `rateLimitResetCredits` summary. The dashboard displays the available reset count and every returned detail row, including reset type/status, grant time, and expiry. An unavailable detail list is stated explicitly; null expiry is shown as no expiry, while an omitted expiry remains unknown. Opaque reset IDs and raw account responses are not exposed. The active projects/sessions panel now follows quota cards, reset-credit information, and the update footer. CLI quota calculations and local history storage are unchanged.

Tauri quota refresh prefers the newest installed Codex Desktop executable so the dashboard can use its available per-credit expiry details. A process-scoped `CODEX_PACE_CODEX` path overrides that choice, and PATH remains the fallback when no Desktop executable is installed. The standalone CLI and `pace-probe` retain PATH-first behavior. Protocol syntax continues to be selected from the chosen executable's local help.

Live App Server verification succeeded with PATH Codex `0.142.5` and the currently installed desktop Codex `0.169.0-alpha.11.1`, both using the locally advertised `codex app-server --stdio` launch. The PATH version returned a reset count without per-credit details; the desktop version returned available reset detail rows with expiry timestamps. Exact account counts and dates were not written to this document. The earlier 0.160.0 compatibility run remains historical evidence; that binary is no longer the installed desktop version.

Verification: `cargo fmt --all -- --check`, `cargo check --workspace`, `cargo test --workspace` (56 passed, 2 local-state tests ignored), `cargo clippy --workspace --all-targets -- -D warnings`, UI presentation/reset-credit tests (23), TypeScript typecheck, ESLint, Vite production build, `graphify update .`, and `git diff --check` passed. `pace-probe` succeeded against PATH Codex 0.142.5 and Desktop Codex 0.169.0-alpha.11.1; the Tauri source-selection precedence test passed. `tauri build --bundles nsis` produced `target/release/bundle/nsis/Codex Pace_0.1.25_x64-setup.exe` (6,925,375 bytes; SHA-256 `C494015CECAF0C67984AE31B96EF5A21AC5F892935EE7EBA20AA8EBEFAED1397`). The package was built but not installed over the already-running 0.1.24 desktop instance; new installed-window visual acceptance remains pending.
