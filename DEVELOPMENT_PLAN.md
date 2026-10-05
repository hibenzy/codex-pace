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

and suppress authoritative pace metrics.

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
Windows 11
```

The first supported production platform is Windows x64.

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
4. Provide Tray show/hide, disable-click-through, and reset-position actions.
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
5. Validate Windows 10/11 packaging and optional asset inclusion; document any untested platform explicitly.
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

`status` and `refresh` each perform one live App Server read and do not use caching, background monitoring, or history storage. `doctor` performs a temporary SQLite write/read check only when the `sqlite3` executable is available. Persistent history remains Phase 7. Phase 5 remains unimplemented, including cross-snapshot anchor/reset/staleness detection. Dashboard, Tray, scheduled refresh, and all pet tasks remain future work. This CLI milestone does not satisfy MVP section 24 or BASE-VERIFIED section 27, and does not authorize PET-01.
