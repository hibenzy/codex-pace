# Codex Pace — AGENTS.md

## 1. Project identity

Project name: **Codex Pace**

Repository name:

```text
codex-pace
```

Codex Pace is a local desktop utility for monitoring Codex usage limits and comparing quota consumption against elapsed quota-window time.

The primary user question is not merely:

> How much quota is left?

It is:

> Am I consuming my Codex quota faster or slower than the rate required to use it evenly until reset?

The application must make this answer immediately visible.

---

## 2. Primary product goals

The application must:

1. Read Codex account rate-limit information from the local Codex App Server.
2. Never depend on screenshots, OCR, DOM scraping, or the Codex desktop UI.
3. Dynamically discover quota windows instead of assuming fixed 5-hour and 7-day limits.
4. Calculate quota consumption relative to elapsed time.
5. Present the result through a lightweight Windows system-tray application.
6. Preserve a cross-platform architecture for future macOS/Linux support.
7. Store optional local history for usage trend visualization.
8. Later expose the same data to Codex through a local plugin/Skill/MCP integration.

---

## 3. Non-goals

Do not implement the following in the MVP:

- OpenAI API billing analytics.
- Token-level cost accounting.
- Automated model switching.
- Automated submission of Codex tasks.
- Browser automation.
- Codex Desktop UI modification.
- Authentication-token extraction.
- Direct manipulation of Codex credential files.
- Cloud account synchronization.
- Public plugin-directory publishing.
- Mobile applications.

These may be evaluated separately after the core application is stable.

---

## 4. Technology stack

Use:

- Rust for quota acquisition, calculations, storage, and backend logic.
- Tauri 2 for the desktop application.
- React + TypeScript for the UI.
- Vite for frontend tooling.
- SQLite for historical snapshots.
- Serde for JSON serialization.
- Tokio for asynchronous process/RPC handling.

Prefer small, well-maintained dependencies.

Avoid adding a dependency when the standard library or existing project dependency is sufficient.

---

## 5. Architectural rule

Business logic must not depend on Tauri.

The project should separate:

```text
Codex App Server
       │
       ▼
codex-app-server adapter
       │
       ▼
pace-core
       │
       ├── pace-cli
       ├── desktop app
       └── future MCP/plugin
```

`pace-core` must contain no UI-specific code.

---

## 6. Source of truth

The preferred source of quota data is:

```text
account/rateLimits/read
```

from Codex App Server.

The application must support data shaped conceptually as:

```text
GetAccountRateLimitsResponse
├── ordinaryUsageAllowed
├── rateLimits
├── rateLimitsByLimitId
├── rateLimitResetCredits
├── accountId
└── rateLimitUpsell
```

A rate-limit snapshot may contain:

```text
limitId
limitName
normalModelSlug
primary
secondary
credits
individualLimit
```

A rate-limit window may contain:

```text
usedPercent
windowDurationMins
resetsAt
```

Do not assume that:

```text
primary == 5 hours
secondary == 7 days
```

Do not assume both windows are always present.

Do not assume there is only one `limitId`.

---

## 7. Protocol compatibility

The Codex App Server protocol is evolving.

Therefore:

- isolate all JSON-RPC code in the app-server adapter;
- preserve unknown JSON fields where practical;
- treat optional fields as genuinely optional;
- never crash because a secondary quota window is missing;
- prefer `rateLimitsByLimitId` when available;
- retain compatibility with the legacy `rateLimits` view;
- add protocol fixtures from real sanitized responses;
- keep parsing tolerant of additive schema changes.

At startup, detect the installed `codex` executable.

Do not hard-code one App Server CLI syntax without checking the installed version.

Where necessary, inspect:

```text
codex app-server --help
```

and select the supported stdio invocation.

---

## 8. Authentication and security

Codex Pace must not extract, display, copy, upload, or persist ChatGPT/Codex authentication tokens.

Use the authentication mechanism already supported by the Codex App Server.

Do not:

- parse browser cookies;
- scrape OAuth tokens;
- transmit credentials to a Codex Pace server;
- log authentication headers;
- include account IDs in diagnostic exports unless explicitly requested.

The MVP should have no Codex Pace cloud backend.

All history must remain local.

---

## 9. Quota-window model

Internally represent every quota window independently.

Example:

```rust
struct QuotaWindow {
    limit_id: String,
    limit_name: Option<String>,
    slot: WindowSlot,
    used_percent: f64,
    window_duration_minutes: Option<i64>,
    resets_at: Option<i64>,
}
```

`WindowSlot` should describe protocol position rather than duration:

```rust
enum WindowSlot {
    Primary,
    Secondary,
    Other(String),
}
```

Never use internal fields such as:

```text
five_hour
weekly
```

The display layer may derive friendly names:

```text
300 min   -> 5 hours
10080 min -> 7 days
```

but these are presentation labels only.

---

## 10. Pace calculations

For a window with:

```text
U = used fraction
D = window duration
R = reset timestamp
N = current timestamp
```

derive:

```text
S = R - D
```

where `S` is the inferred window start.

Elapsed fraction:

```text
T = clamp((N - S) / D, 0, 1)
```

Quota pace delta:

```text
pace_delta = U - T
```

Display it in percentage points:

```text
pace_delta_pp = (U - T) * 100
```

Example:

```text
used       = 61%
elapsed    = 43%
pace delta = +18 percentage points
```

A positive value means usage is ahead of time.

A negative value means usage is behind time.

---

## 11. Pace ratio

Calculate:

```text
pace_ratio = U / T
```

when `T` is sufficiently greater than zero.

Example:

```text
usage   = 60%
elapsed = 40%

pace_ratio = 1.50
```

Meaning:

```text
Current consumption is 1.50× the even-use pace.
```

Do not show unstable ratios during the very beginning of a window.

Use a configurable minimum elapsed threshold.

Initial default:

```text
min_elapsed_for_ratio = 0.02
```

---

## 12. Remaining sustainable pace

Calculate:

```text
remaining_pace_ratio =
    (1 - U) / (1 - T)
```

Example:

```text
usage   = 61%
elapsed = 43%

remaining_pace_ratio =
39 / 57
≈ 0.684
```

Interpretation:

```text
To make the remaining quota last until reset,
future usage should average approximately 0.68×
the original even-use rate.
```

Handle divisions near zero safely.

---

## 13. Projected exhaustion

An optional derived metric is:

```text
projected_total_usage = U / T
```

Example:

```text
U = 0.60
T = 0.40

projected_total_usage = 1.50
```

Display:

```text
Projected end-of-window consumption: 150%
```

This is a simple linear projection, not a prediction model.

The UI must clearly label it as an estimate.

---

## 14. Data-quality states

Do not blindly trust every reset timestamp.

Implement:

```rust
enum DataQuality {
    Reliable,
    InsufficientData,
    MissingDuration,
    MissingResetTime,
    AnchorUncertain,
    ResetDetected,
    BackendChanged,
    Stale,
}
```

Possible anomaly examples:

- `usedPercent == 0` while `resetsAt` continuously moves forward with current time;
- reset timestamp changes unexpectedly without usage resetting;
- a quota bucket disappears;
- a new quota bucket appears;
- duration changes;
- reset time is already in the past;
- backend temporarily returns incomplete data.

When confidence is low:

- continue displaying raw usage;
- display the reset time if meaningful;
- suppress misleading pace calculations;
- show a small data-quality indicator.

Never invent missing values.

---

## 15. Snapshot history

Persist sanitized quota snapshots locally.

Suggested logical record:

```text
timestamp
limit_id
limit_name
window_slot
used_percent
window_duration_minutes
resets_at
data_quality
```

Do not store authentication data.

The database must tolerate new limit IDs and new window durations.

---

## 16. Refresh strategy

Default behavior:

```text
startup refresh
manual refresh
periodic refresh
```

Initial periodic interval:

```text
60 seconds
```

Make it configurable.

Avoid multiple concurrent refreshes.

If a refresh is already running, reuse or skip it.

Use exponential backoff after repeated failures.

The application should also be capable of consuming future App Server rolling rate-limit notifications, but polling remains the reliable MVP behavior.

---

## 17. System tray

Windows system tray is the primary MVP interface.

The tray must expose:

```text
Open dashboard
Refresh now
Pause automatic refresh
Settings
About
Quit
```

The tooltip should show the most important quota state.

Example:

```text
Codex Pace
Weekly: 61% used · +18pp ahead
5h: 42% used · -6pp behind
```

If multiple quota buckets exist, prioritize the most constrained window.

---

## 18. Dashboard

Each quota window should visually compare:

```text
usage progress
time progress
```

Prefer a shared scale.

Example concept:

```text
0%                                      100%
Usage ████████████████████ 61%
Time  ──────────────▲       43%

Pace: +18pp
Rate: 1.42×
Reset: 3d 4h
```

Do not rely on color alone.

Always include numeric values and text labels.

---

## 19. Status classification

Default configurable classification:

```text
pace_delta < -10pp
    SPARE

-10pp <= pace_delta <= +5pp
    ON_TRACK

+5pp < pace_delta <= +15pp
    AHEAD

pace_delta > +15pp
    FAST
```

Negative delta means quota is being consumed more slowly than the even-use baseline.

These thresholds are UI guidance only.

They must not alter data.

---

## 20. Testing rules

Every pace formula requires unit tests.

Cover at minimum:

- exact match;
- usage ahead;
- usage behind;
- beginning of window;
- end of window;
- missing duration;
- missing reset time;
- reset timestamp in past;
- 0% usage;
- 100% usage;
- missing secondary;
- multiple limit IDs;
- changed reset timestamp;
- changed window duration;
- malformed JSON;
- unknown additive JSON fields.

Use fixture-based tests for App Server responses.

No test may require a real ChatGPT account unless explicitly marked as an integration test.

---

## 21. Logging

Logs must be useful but privacy-preserving.

Allowed:

```text
rate-limit refresh succeeded
3 limit windows parsed
weekly anchor changed
app-server exited with code X
```

Avoid logging:

```text
OAuth tokens
Authorization headers
full account identifiers
conversation content
Codex prompts
```

Support a diagnostic mode that still redacts sensitive values.

---

## 22. Error handling

User-facing errors should distinguish:

```text
Codex executable not found
Codex App Server failed to start
Not authenticated
RPC initialization failed
Rate limits unavailable
Network unavailable
Unsupported protocol response
Database failure
```

Do not collapse all failures into "Unknown error".

---

## 23. Development discipline

For every implementation task:

1. Inspect existing architecture first.
2. Modify the smallest appropriate layer.
3. Do not duplicate pace calculations in UI code.
4. Add tests before considering the task complete.
5. Run formatter and linter.
6. Run Rust tests.
7. Run TypeScript checks.
8. Update project documentation when architecture changes.

Do not perform unrelated refactors.

---

## 24. Definition of done

A feature is complete only when:

- implementation exists;
- tests pass;
- error paths are handled;
- UI does not crash with missing quota fields;
- no authentication material is exposed;
- documentation reflects material architecture changes.

---

## 25. Priority rule

When choosing between:

```text
more features
```

and:

```text
more reliable quota interpretation
```

always prioritize reliability.

Codex Pace must never provide precise-looking but knowingly unreliable quota guidance.

---

## 26. Current development is frozen

This revision adds future planning only. Preserve the current first implementation milestone exactly:

```text
Phase 0 → Phase 1 → Phase 2 → Phase 3 → Phase 4 → Phase 6
```

Do not change Phase 1's protocol-spike goal, task order, or acceptance criteria. Do not insert pet code, animation tooling, window work, or new presentation contracts into that milestone.

The SPARE classification above synchronizes this document with the existing ARCHITECTURE.md definition; it does not introduce a new pet-driven formula or change the milestone order.

## 27. Independent Presentation Layers

Keep Dashboard, Tray, CLI, and future Plugin/MCP interfaces. Add Codex Cat as an optional, independent Presentation Layer hosted by the existing Tauri desktop application.

Codex Cat means this project's desktop companion. It does not assume an official Codex pet API or modify the Codex desktop application.

Only pace-core owns quota formulas, quality evaluation, classification, and, when added later, shared summary selection. Pet code maps computed semantic states to visual states. It must never recompute usage/time ratios, classify numeric thresholds, infer resets, select the most constrained window independently, or call the App Server directly.

Do not put PetState, animations, window APIs, or pet settings in pace-core.

## 28. Pet implementation gate

Codex Cat is not an MVP requirement or release blocker.

Pet implementation may begin only after BASE-VERIFIED, defined in DEVELOPMENT_PLAN.md. Writing these planning sections does not satisfy that gate.

Until then, do not add pet runtime dependencies, assets, crates, windows, or required CI jobs. An unavailable pet, missing skin, or unsupported transparency capability must not prevent the base application from building or running.

## 29. Pet behavior and boundaries

Use the architecture's canonical mapping:

```text
unavailable/unknown → UNKNOWN
unreliable or stale → UNCERTAIN
confirmed blocked/exhausted → RESTING
FAST → ALARMED
AHEAD → CAUTIOUS
ON_TRACK → CALM
SPARE → PLAYFUL
confirmed reset event → RESET_CELEBRATION (transient)
```

Use a fresh, reliable core summary before normal pace animations. A temporary communication failure must never look like zero usage or restored quota.

Keep visibility, dragging, refresh activity, and monitoring pause separate from PetState. Hidden pets do not stop monitoring; paused animation does not pause monitoring.

Use bundled local assets through a versioned animation manifest. Provide a static fallback and reduced-motion mode. No runtime image generation, model calls, executable skin scripts, or remote skin downloads are required.

Interactions may open the dashboard/settings, request a refresh through the existing service, move/hide the pet, or change presentation preferences. They must not submit Codex work, switch models, or change account quota.

## 30. Pet verification and document consistency

Verify semantic mapping, quality precedence, reset-event deduplication, snapshot ordering, reconnect behavior, window recovery, and failure isolation. Prove that identical core output gives consistent Dashboard, Tray, CLI, and Pet text values.

ARCHITECTURE.md owns the detailed presentation contract and state machine. DEVELOPMENT_PLAN.md owns BASE-VERIFIED and PET-01 through PET-05. Keep the state names and gate identical across all three documents.

## 31. Version every delivered update

Every update packaged or delivered for this project must receive a new semantic version so the running application can be identified. Increment the patch version by default; use a minor or major increment when the scope warrants it. Keep the Rust workspace, Cargo lockfile, Tauri config, frontend package and lockfile, About display, and current artifact/document references synchronized. Preserve historical verification records and artifact names as historical evidence.
