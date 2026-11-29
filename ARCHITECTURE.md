# Codex Pace — ARCHITECTURE.md

## 1. Overview

Codex Pace is a local-first quota pacing monitor for Codex.

Its architecture is designed around three principles:

```text
Structured data instead of UI scraping
Dynamic quota discovery instead of hard-coded limits
Shared core logic instead of UI-specific calculations
```

High-level architecture:

```text
┌───────────────────────────────────────────────┐
│                 Codex Backend                 │
└──────────────────────┬────────────────────────┘
                       │
                       ▼
┌───────────────────────────────────────────────┐
│             Codex App Server                  │
│                                               │
│ account/rateLimits/read                       │
│ account/rateLimits/updated                    │
└──────────────────────┬────────────────────────┘
                       │ JSON-RPC / stdio
                       ▼
┌───────────────────────────────────────────────┐
│        codex-app-server adapter               │
│                                               │
│ process lifecycle                             │
│ initialize handshake                          │
│ RPC request/response                          │
│ protocol compatibility                        │
└──────────────────────┬────────────────────────┘
                       │
                       ▼
┌───────────────────────────────────────────────┐
│                pace-core                      │
│                                               │
│ normalization                                 │
│ pacing calculations                           │
│ anomaly detection                             │
│ status classification                         │
└──────────────┬────────────────┬───────────────┘
               │                │
               │                ▼
               │        ┌──────────────────┐
               │        │ pace-storage     │
               │        │ SQLite           │
               │        └──────────────────┘
               │
       ┌───────┴─────────┐
       │                 │
       ▼                 ▼
┌──────────────┐   ┌──────────────┐
│ Desktop App  │   │ pace-cli     │
│ Tauri        │   │ JSON/Text    │
└──────────────┘   └───────┬──────┘
                           │
                           ▼
                  ┌────────────────┐
                  │ Future Plugin  │
                  │ Skill / MCP    │
                  └────────────────┘
```

---

# 2. Repository layout

Recommended structure:

```text
codex-pace/
├── AGENTS.md
├── ARCHITECTURE.md
├── DEVELOPMENT_PLAN.md
├── README.md
├── Cargo.toml
│
├── crates/
│   ├── pace-core/
│   │   ├── Cargo.toml
│   │   └── src/
│   │
│   ├── codex-app-server/
│   │   ├── Cargo.toml
│   │   └── src/
│   │
│   ├── pace-storage/
│   │   ├── Cargo.toml
│   │   └── src/
│   │
│   └── pace-cli/
│       ├── Cargo.toml
│       └── src/
│
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/
│   ├── icons/
│   └── src/
│
├── ui/
│   ├── package.json
│   ├── tsconfig.json
│   ├── vite.config.ts
│   └── src/
│
├── plugin/
│   ├── plugin.json
│   ├── mcp.json
│   └── skills/
│       └── codex-pace/
│           └── SKILL.md
│
├── fixtures/
│   └── rate-limits/
│
└── docs/
    ├── protocol.md
    ├── calculations.md
    └── troubleshooting.md
```

The `plugin/` directory may remain absent until the desktop MVP is stable.

---

# 3. Components

## 3.1 codex-app-server

Responsibility:

```text
Codex process and protocol integration only
```

It must not calculate pacing.

Primary responsibilities:

- locate Codex executable;
- launch Codex App Server;
- initialize JSON-RPC session;
- perform `account/rateLimits/read`;
- parse responses;
- consume rate-limit update notifications where available;
- restart process after failure;
- expose typed Rust structures.

Suggested API:

```rust
pub struct CodexAppServerClient;

impl CodexAppServerClient {
    pub async fn connect(config: AppServerConfig) -> Result<Self>;

    pub async fn read_rate_limits(
        &self,
    ) -> Result<AccountRateLimits>;

    pub async fn shutdown(&self) -> Result<()>;
}
```

The adapter owns process lifecycle.

---

# 4. App Server transport

Use stdio JSON-RPC.

Conceptual startup:

```text
Codex Pace
    │
    ├── spawn codex app-server
    │
    ├── send initialize
    │
    ├── receive initialize result
    │
    ├── send initialized
    │
    └── send account/rateLimits/read
```

Do not tie the application to one command-line spelling.

At runtime the adapter may inspect the installed Codex App Server capabilities.

Protocol framing must remain isolated from pace logic.

---

# 5. Raw protocol model

Maintain protocol-facing structures close to the upstream schema.

Example:

```rust
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRateLimitWindow {
    pub used_percent: f64,
    pub window_duration_mins: Option<i64>,
    pub resets_at: Option<i64>,
}
```

and:

```rust
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRateLimitSnapshot {
    pub limit_id: Option<String>,
    pub limit_name: Option<String>,
    pub normal_model_slug: Option<String>,
    pub primary: Option<RawRateLimitWindow>,
    pub secondary: Option<RawRateLimitWindow>,
}
```

Unknown upstream fields must not cause deserialization failures.

---

# 6. Normalized domain model

Convert raw protocol responses into a stable internal model.

Example:

```rust
pub struct QuotaSnapshot {
    pub captured_at: DateTime<Utc>,
    pub windows: Vec<QuotaWindow>,
    pub ordinary_usage_allowed: Option<bool>,
}

pub struct QuotaWindow {
    pub key: QuotaWindowKey,
    pub limit_name: Option<String>,
    pub normal_model_slug: Option<String>,
    pub used_percent: f64,
    pub duration: Option<Duration>,
    pub resets_at: Option<DateTime<Utc>>,
}

pub struct QuotaWindowKey {
    pub limit_id: String,
    pub slot: WindowSlot,
}
```

Possible keys:

```text
codex / Primary
codex / Secondary
codex_bengalfox / Primary
future_limit / Primary
```

This architecture permits arbitrary future quota buckets.

---

# 7. Window labels

The domain layer must not define:

```text
five-hour quota
weekly quota
```

as permanent types.

The presentation layer can derive labels.

Example:

```rust
fn friendly_duration(minutes: i64) -> String
```

Possible outputs:

```text
300     -> 5 hours
1440    -> 24 hours
10080   -> 7 days
43200   -> 30 days
```

If duration is unknown:

```text
Codex primary limit
```

or use `limitName`.

---

# 8. Pace engine

The pace engine receives:

```text
QuotaWindow
Current time
Previous snapshots
Configuration
```

and produces:

```rust
pub struct PaceAnalysis {
    pub usage_fraction: f64,
    pub elapsed_fraction: Option<f64>,
    pub remaining_time: Option<Duration>,
    pub pace_delta_pp: Option<f64>,
    pub pace_ratio: Option<f64>,
    pub sustainable_remaining_ratio: Option<f64>,
    pub projected_total_percent: Option<f64>,
    pub classification: PaceClassification,
    pub quality: DataQuality,
}
```

---

# 9. Elapsed-time calculation

When duration and reset time exist:

```text
duration_seconds =
    windowDurationMins × 60

window_start =
    resetsAt - duration_seconds

elapsed_seconds =
    now - window_start

elapsed_fraction =
    elapsed_seconds / duration_seconds
```

Clamp the display fraction to:

```text
0 ≤ elapsed_fraction ≤ 1
```

Retain anomaly information before clamping.

---

# 10. Pace delta

Define:

```text
usage_fraction = usedPercent / 100

pace_delta =
    usage_fraction - elapsed_fraction
```

Display:

```text
pace_delta_pp =
    pace_delta × 100
```

Interpretation:

```text
+20pp = quota consumption is substantially ahead
  0pp = quota usage matches time progression
-20pp = quota consumption is behind time progression
```

This is the primary Codex Pace metric.

---

# 11. Pace ratio

Define:

```text
pace_ratio =
    usage_fraction / elapsed_fraction
```

Example:

```text
usage   60%
time    40%

ratio = 1.5×
```

Do not calculate if elapsed time is too close to zero.

---

# 12. Sustainable remaining pace

Define:

```text
remaining_quota =
    1 - usage_fraction

remaining_time =
    1 - elapsed_fraction

sustainable_remaining_ratio =
    remaining_quota / remaining_time
```

Interpretation:

```text
1.00× = continue at even baseline pace
0.65× = future consumption should be slower
1.40× = substantial quota remains relative to time
```

This is useful for planning the rest of the development window.

---

# 13. Classification engine

Initial defaults:

```text
SPARE
pace_delta < -10pp

ON_TRACK
-10pp <= pace_delta <= +5pp

AHEAD
+5pp < pace_delta <= +15pp

FAST
pace_delta > +15pp
```

Thresholds belong in configuration.

Do not encode them into calculation formulas.

---

# 14. Data confidence

Rate-limit data can occasionally be incomplete or inconsistent.

The analysis engine therefore evaluates both:

```text
value
```

and:

```text
confidence
```

Possible states:

```text
Reliable
InsufficientData
AnchorUncertain
BackendChanged
Stale
```

---

# 15. Sliding reset detection

For consecutive observations:

```text
sample A:
captured_at = T1
resets_at   = R1

sample B:
captured_at = T2
resets_at   = R2
```

calculate:

```text
sample_delta = T2 - T1
reset_delta  = R2 - R1
```

If:

```text
reset_delta ≈ sample_delta
```

across multiple samples while usage remains zero or unchanged, the backend may be returning an unanchored/sliding reset.

Flag:

```text
AnchorUncertain
```

Do not present pace delta as authoritative.

When duration and reset time are valid, continue to show the elapsed-time fraction (`now - (resets_at - duration)`) even when the reset anchor is uncertain or the sample is stale. Suppress the pace comparison, ratios, projection, and classification that depend on trustworthy quota timing; do not hide the independently computed time progress.

---

# 16. Reset detection

A probable genuine reset can be detected when:

```text
usedPercent drops substantially
```

and/or:

```text
reset timestamp advances by approximately one window
```

Persist an event:

```text
QuotaResetDetected
```

Do not delete prior history.

---

# 17. Bucket-change detection

Compare current and previous sets of:

```text
(limit_id, slot, duration)
```

Detect:

```text
bucket appeared
bucket disappeared
duration changed
reset anchor changed
```

These events are useful both for troubleshooting and future protocol compatibility.

---

# 18. Storage

Use SQLite.

Initial schema:

```sql
CREATE TABLE quota_snapshots (
    id INTEGER PRIMARY KEY,
    captured_at INTEGER NOT NULL,
    limit_id TEXT NOT NULL,
    limit_name TEXT,
    window_slot TEXT NOT NULL,
    used_percent REAL NOT NULL,
    window_duration_minutes INTEGER,
    resets_at INTEGER,
    data_quality TEXT NOT NULL
);
```

Indexes:

```sql
CREATE INDEX idx_quota_window_time
ON quota_snapshots (
    limit_id,
    window_slot,
    captured_at
);
```

Add schema migrations from the beginning.

---

# 19. Retention

Initial history-retention default:

```text
90 days
```

Make it configurable.

Historical usage records are tiny, so aggressive pruning is unnecessary.

---

# 20. Desktop backend

Tauri backend responsibilities:

- own application state;
- start/stop App Server client;
- schedule refreshes;
- write snapshots;
- expose sanitized state to frontend;
- manage system tray;
- send frontend events after refresh.

Suggested commands:

```text
get_current_status
refresh_now
get_history
get_settings
update_settings
get_diagnostics
```

---

# 21. Frontend

React/TypeScript should remain presentation-focused.

It should not calculate core pace metrics.

Frontend receives:

```typescript
type WindowViewModel = {
  id: string;
  label: string;
  usedPercent: number;
  elapsedPercent?: number;
  resetAt?: string;
  remainingText?: string;
  paceDeltaPp?: number;
  paceRatio?: number;
  sustainableRatio?: number;
  classification: string;
  quality: string;
};
```

---

# 22. Main dashboard

Recommended layout:

```text
Codex Pace
────────────────────────────────

5 hours
Usage   ████████████████ 58%
Time    ───────────▲      42%

+16pp ahead
1.38× pace

Reset in 2h 54m


7 days
Usage   ███████████ 39%
Time    ───────────────▲ 55%

-16pp behind
0.71× pace

Reset in 3d 4h
```

When three or more quota windows exist, use cards sorted by urgency.

---

# 23. Urgency ranking

Possible score:

```text
critical first:
ordinaryUsageAllowed == false

then:
highest positive pace_delta

then:
highest usedPercent

then:
shortest remaining time
```

This ranking does not alter quota values. For the later shared presentation contract, centralize semantic summary selection in pace-core so Tray and Pet do not implement separate urgency rules. Do not add this work to the current first implementation milestone.

---

# 24. Tray indicator

The tray icon should summarize the most constrained reliable quota window.

Possible tooltip:

```text
Codex Pace
Weekly +18pp ahead
61% used · 43% elapsed
```

Future versions may optionally display a numeric overlay.

Do not make icon color the only status signal.

---

# 25. CLI

Provide:

```text
codex-pace status
```

Example:

```text
Codex Pace

5 hours
Usage:    58%
Elapsed:  42%
Delta:   +16pp
Pace:     1.38×
Reset:    2h 54m

7 days
Usage:    39%
Elapsed:  55%
Delta:   -16pp
Pace:     0.71×
Reset:    3d 4h
```

Machine-readable mode:

```text
codex-pace status --json
```

The CLI is important because it becomes a stable bridge for:

- debugging;
- scripts;
- Codex integration;
- future plugins.

---

# 26. Codex plugin architecture

Plugin integration is a post-MVP extension covered by DEVELOPMENT_PLAN.md Phases 15–17. Phase 2 in that plan remains the App Server adapter.

Use a local plugin because the functionality depends on:

```text
local process
local Codex installation
local authenticated App Server
```

Proposed package:

```text
plugin/
├── plugin.json
├── mcp.json
└── skills/
    └── codex-pace/
        └── SKILL.md
```

Possible local MCP executable:

```text
codex-pace-mcp
```

Expose read-only tools such as:

```text
get_codex_pace
get_codex_windows
get_codex_pace_history
```

No quota-changing tool is required.

---

# 27. Plugin behavior

A user should eventually be able to ask:

```text
How much Codex quota do I have left?
```

or:

```text
$codex-pace
```

and receive:

```text
5h:
58% used
42% elapsed
+16pp ahead

Weekly:
39% used
55% elapsed
-16pp behind

The 5-hour window is currently the tighter constraint.
```

The plugin must consume the same `pace-core` calculations as the desktop application.

Never reimplement formulas in `SKILL.md`.

---

# 28. Failure isolation

If SQLite fails:

```text
current quota display should still work
```

If history fails:

```text
live monitoring should still work
```

If the frontend crashes:

```text
isolate and recover the affected window; keep monitoring and other interfaces available. Shut down the App Server adapter cleanly when the application itself exits
```

If the App Server exits:

```text
retry with backoff
```

Avoid one component failure taking down unrelated features.

---

# 29. Privacy

Codex Pace is local-first.

The MVP makes no network requests of its own other than those performed through the Codex App Server.

Do not add telemetry by default.

If telemetry is ever introduced, it must be explicit opt-in.

---

# 30. Future extensions

Possible later features:

```text
historical charts
development-session budget
daily target allocation
quota exhaustion estimate
model-aware recommendations
multi-account support
notifications
macOS menu bar
Linux tray
plugin MCP integration
CSV/JSON history export
```

These must not compromise the simplicity of the MVP.

---

# 31. Architectural principle

The central invariant of Codex Pace is:

```text
Raw quota data
        +
elapsed quota-window time
        =
actionable pacing information
```

Everything else is secondary.

---

# 32. Codex Cat: optional Presentation Layer

Codex Cat remains an optional post-MVP presentation layer and is never an MVP blocker. Preserve the first milestone: Phase 0 → 1 → 2 → 3 → 4 → 6. Pet implementation requires BASE-VERIFIED. PET-01 defines its shared contract and presenter; PET-02 adds a hidden-by-default, on-demand floating window; PET-03 adds bundled animation resources and artwork.

Codex Cat is a local desktop companion owned by Codex Pace, not a dependency on an official Codex pet API. Reuse Rust, Tauri 2, React, and TypeScript; do not introduce another desktop runtime.

| Layer | Responsibility |
|---|---|
| App Server adapter | Acquire upstream data and manage protocol/process lifecycle |
| pace-core | Normalize, calculate, evaluate quality, classify, select shared semantic summary |
| Desktop backend | Own refresh scheduling, cached analysis, presentation event delivery and commands |
| Dashboard / Tray | Existing detailed and compact presentations |
| CLI / future Plugin/MCP | Existing text/structured consumers of the shared core |
| Pet presenter | Map computed semantic states to PetState and animation IDs |
| Pet window / renderer | Render local assets and handle desktop interactions |

The Pet presenter cannot call the adapter, query SQLite directly, or import quota calculation helpers. It consumes already computed results. pace-core does not depend on the presenter.

Suggested future locations, created only after the gate:

```text
src-tauri/src/pet_window.rs
src-tauri/src/presentation_events.rs
ui/src/pet/PetPresenter.ts
ui/src/pet/PetWindow.tsx
ui/src/pet/AnimationRenderer.tsx
ui/src/pet/contracts.ts
ui/public/pets/codex-cat/manifest.json
fixtures/pet/
docs/pet.md
```

# 33. Shared read-only presentation contract

Add a versioned, sanitized contract in PET-01 without breaking existing CLI or desktop fields. The following is a target shape, not a requirement to rewrite the current MVP:

```typescript
type CorePetSummary = {
  selectedWindowId?: string;
  quality: "reliable" | "uncertain" | "stale" | "unavailable";
  availability: "available" | "blocked" | "exhausted" | "unknown";
  classification?: "SPARE" | "ON_TRACK" | "AHEAD" | "FAST";
  reasonCode: string;
};

type PresentationSnapshotV1 = {
  schemaVersion: 1;
  streamId: string;
  revision: number;
  capturedAt: number | null; // UTC Unix seconds; null before the first snapshot
  analyzedAt: number; // UTC Unix seconds
  monitoringPaused: boolean;
  refreshInProgress: boolean;
  connection: "connected" | "reconnecting" | "unavailable";
  summary: CorePetSummary;
  windows: WindowViewModel[];
  events: Array<{
    id: string;
    windowId: string;
    kind: "quota_reset_confirmed";
    occurredAt: number;
  }>;
};
```

The Rust contract serializes these timestamps as UTC Unix seconds (`capturedAt` is null before the first quota snapshot). `WindowViewModel` carries `windowId`, the stable serialized `QuotaWindowKey`, display name, raw usage/duration/reset values, and the existing `PaceAnalysis`. `windowId` is derived from the key using an unambiguous encoding; it is never a localized label. Reset-event `occurredAt` is also UTC Unix seconds.

pace-core computes summary quality, availability, classification, window selection, and reset semantics. The backend supplies transport revision, service status, and serialized timestamps. Window IDs derive from QuotaWindowKey, never from labels such as “weekly”.

The backend uses the existing refresh pipeline: one App Server client and one scheduler for all desktop windows. A second window must not create another polling loop. Local timer ticks may ask pace-core to recompute time-dependent analysis using the last observation; they must not mark old observations fresh or call the server every animation frame.

Do not change the default 60-second acquisition interval. When monitoring is paused or acquisition fails, the backend continues updating data age/quality through pace-core. Pet rendering cannot extend freshness.

Deliver an initial full snapshot and subsequent full snapshots through a backend bridge; subscribe before fetching the initial snapshot and discard out-of-order revisions within the same stream. On backend restart, reset the revision cursor only through reconnect/bootstrap with the new streamId. Unknown schema versions enter UNKNOWN and request a supported snapshot; unknown enum values degrade safely.

No account IDs, tokens, raw RPC envelopes, prompts, or conversation content belong in this contract.

## 33.1 Shared summary selection

Implement this later in pace-core, not in PetPresenter:

1. Use fresh, confirmed account-wide blocking information when its scope is known.
2. Otherwise summarize explicitly configured/relevant quota buckets. A blocked model-specific bucket does not imply every model is blocked; include its identity and reason in text.
3. Until an explicit model/window scope is configured, treat every window returned by the current authenticated App Server response as relevant to the shared summary. Rank reliable windows by confirmed selected-window exhaustion, then FAST/AHEAD/ON_TRACK/SPARE, then higher pace delta, higher usage, shorter remaining time, and stable window key as the final tie-breaker. Missing ranking values sort last. The selected window identity and reason code must accompany model/window-specific constraints.
4. If a relevant window is missing, stale, or uncertain and the overall constraint cannot be established, expose uncertain/unavailable summary quality. Keep usable individual windows visible in the dashboard without declaring the whole account safe.
5. Unknown applicability remains explicit. Do not silently choose a new account/model scope.

Do not infer blocked state from a positive pace delta. Do not equate credits or missing fields with usable quota. `ordinaryUsageAllowed == false` is account-wide blocked evidence; 100% use can establish exhaustion only for the selected quota window and must retain that window's identity. Missing `ordinaryUsageAllowed` alone does not establish blocking or exhaustion. Confirmed reset events require a core decision based on current evidence.

# 34. Pet State machine

PetState is presentation-only:

```typescript
type PetState =
  | "UNKNOWN"
  | "UNCERTAIN"
  | "RESTING"
  | "ALARMED"
  | "CAUTIOUS"
  | "CALM"
  | "PLAYFUL"
  | "RESET_CELEBRATION";
```

Apply this precedence to every accepted snapshot:

| Priority | Input condition | PetState | Default visual |
|---|---|---|---|
| 1 | No usable snapshot, incompatible schema, connection unavailable/reconnecting, or summary unavailable | UNKNOWN | Neutral question pose |
| 2 | Summary quality uncertain/stale | UNCERTAIN | Quiet thinking pose |
| 3 | Reliable availability blocked/exhausted | RESTING | Sleeping, with explicit quota restriction text |
| 4 | Availability unknown or classification absent/unrecognized | UNKNOWN | Neutral question pose |
| 5 | Reliable FAST | ALARMED | Alert pose |
| 6 | Reliable AHEAD | CAUTIOUS | Watchful pose |
| 7 | Reliable ON_TRACK | CALM | Calm idle |
| 8 | Reliable SPARE | PLAYFUL | Gentle playful idle |

Start at UNKNOWN. Each accepted snapshot replaces the semantic base state. Ordinary animation changes may wait until a frame boundary, capped at 250 ms; UNKNOWN, UNCERTAIN, RESTING, or worsening pace severity must interrupt immediately. Animation timing never postpones updated numeric text.

RESET_CELEBRATION is a transient overlay, not evidence of recovered quota. Enter only for a new, non-replayed quota_reset_confirmed event for the selected window, while current summary quality is reliable and the base state is CALM or PLAYFUL. Deduplicate by event ID; bootstrap/reconnect establishes an event cursor and must not celebrate historical events. If no persistent cursor exists, suppress events in the initial snapshot.

Play once, for at most two seconds; then return to the base state derived from the latest snapshot. A fresh caution, fast, blocked, uncertain, or unavailable state interrupts celebration immediately. Do not queue missed celebrations or infer a reset from an expired countdown.

Visibility (shown/hidden), pointer interaction (idle/hover/drag), motion preference, monitoringPaused, and refreshInProgress are orthogonal presentation/service flags. Paused monitoring has explicit text; it must not look like quota exhaustion. Hiding the window or disabling animation does not pause monitoring.

# 35. Transparent floating desktop window

Use a separate Tauri window labelled codex-cat, sharing the existing desktop process. Target Windows x64 first. Verify actual Tauri/OS capabilities during PET-02; do not promise identical behavior on every compositor.

Requirements:

- Transparent background, undecorated frame, small bounded size, no taskbar clutter where supported.
- Optional always-on-top; no automatic keyboard-focus stealing.
- Drag through an explicit hit region; persist logical position, scale, and monitor association.
- Clamp restored position to a connected monitor's work area. Recover after DPI changes, monitor removal, sleep/resume, or invalid saved coordinates.
- Optional click-through with a guaranteed Tray action to disable click-through, show, or reset position.
- One pet window only; repeated Show requests show the existing instance without taking keyboard focus.
- The visible mini companion is topmost over application windows by default so it can remain visible while Codex has focus; it can be hidden from the tray. A later preference may disable topmost behavior.
- Closing the pet hides it. Quit remains an explicit application action.
- If transparency fails, offer a normal compact window or disable Pet while Dashboard/Tray/CLI keep working.

Grant only narrowly scoped Tauri capabilities for reading sanitized status, requesting existing refresh/navigation commands, and changing pet presentation preferences. Do not expose arbitrary shell execution, filesystem access, or raw App Server RPC.

# 36. Animation resource interface

Use bundled local sprite atlases initially. A versioned manifest separates semantic PetState from artwork:

```typescript
type PetAssetManifestV1 = {
  schemaVersion: 1;
  skinId: string;
  displayName: string;
  license: string;
  attribution?: string;
  states: Record<PetState, string>;
  clips: Record<string, {
    asset: string;
    rowIndex: number;
    frameWidth: number;
    frameHeight: number;
    frameCount: number;
    fps: number;
    loop: boolean;
    anchor: { x: number; y: number };
    fallbackAsset: string;
  }>;
};
```

The renderer exposes load(manifest), play(clipId), setReducedMotion(enabled), pause(), and dispose(). It knows no quota metrics. The presenter translates PetState into clipId through the manifest.

Validate schema version, all required states, clip references, positive finite dimensions/frame counts/fps, atlas bounds, bounded decoded size, and paths restricted to the skin directory. Reject scripts, external URLs, and path traversal. RESET_CELEBRATION must not loop. Assets must include license/provenance information.

Missing/broken clips use a bundled static fallback plus a textual state. Reduced-motion mode uses still poses. Hidden windows stop animation timers; showing resumes with the latest snapshot. Respect a configurable frame cap, initially 15 fps; no continuous rendering while static. Artwork may be generated only after BASE-VERIFIED and is bundled locally; never generate it at runtime. The current `pace-cat` atlas is a transparent RGBA v2 sheet (8 columns × 11 rows, 192 × 208 pixel cells); the versioned manifest maps semantic states to atlas rows and a local static fallback.

# 37. Interaction and settings

| Action | Behavior |
|---|---|
| Hover / accessible focus | Show selected window, usage, elapsed time, delta, quality, last update and pause status |
| Primary click | Open/focus Dashboard |
| Drag | Move Pet; suppress click navigation after a drag |
| Context menu | Open Dashboard, Refresh now, Pet settings, Hide Pet |
| Tray menu | Show/hide Pet, disable click-through, reset position |

Refresh delegates to the existing coalescing/backoff service. Rendering/hovering never triggers acquisition. Data values come unchanged from WindowViewModel; formatting and localization are allowed, quota arithmetic is not.

Store local preferences: enabled (default false), position, scale, skinId, alwaysOnTop (default true for the visible mini companion), clickThrough (default false), reducedMotion (respect system preference), animationEnabled. The current topmost behavior applies across applications, not only Codex. Pet failure must not disable Dashboard, Tray, CLI, history, or future MCP.

An explicit `animationEnabled` preference may override the system reduced-motion setting for the pet sprite only. Disabling animation leaves task/status text and quota monitoring active. Fresh supported task-hook activity may select a visual clip without changing quota-derived `PetState`.

# 38. Delivery and compatibility

Implement PET-01 through PET-05 only after BASE-VERIFIED. Existing Phases 0–20 retain their goals and sequence; Pet tasks form a separate optional track rather than renumbering them. No plugin or cross-platform completion is added to the base gate.

Windows pet support ships separately as an optional post-MVP feature. Native Codex/ChatGPT pet integration, if ever supported and desired, requires a separate capability review; this design assumes no such integration.
