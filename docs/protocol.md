# Codex App Server protocol spike

## Environment checked

Observed on 2026-10-05 in Windows PowerShell:

| Entry point | Detected version | Resolution |
| --- | --- | --- |
| `codex` on the current `PATH` | `codex-cli 0.142.5` | npm-installed `codex.cmd` shim |
| Codex desktop executable | `codex-cli 0.160.0` | `...\OpenAI\Codex\bin\...\codex.exe` |

The probe follows `where.exe codex` order, skips the extensionless npm shim, and launches the first supported `.cmd`, `.bat`, or `.exe` entry. On this machine it selected the npm shim and safely invoked it through `cmd.exe`.

Rust was not installed when work began. The stable MSVC toolchain was installed with `rustup`; Visual Studio Build Tools were already available. Node.js and npm were `v24.18.0` and `12.0.2`.

## Locally advertised launch interface

Both installed versions were checked with:

```text
codex app-server --help
```

The help output supports `--stdio` and `--listen stdio://`; stdio is also the default. The probe prefers the explicit switch when the local help advertises it. The command used for the successful read was:

```text
codex app-server --stdio
```

For the desktop binary, the equivalent invocation is:

```text
codex.exe app-server --stdio
```

The probe does not rely on that spelling alone: it reads the installed CLI help first and selects an advertised stdio form.

## Handshake and request

The App Server accepted newline-delimited JSON messages over stdin/stdout. The probe sent an `initialize` request with client information and `experimentalApi` capability, waited for its response, sent the `initialized` notification, then requested `account/rateLimits/read` with empty parameters. Each response was matched by its request ID; unrelated notifications were skipped.

Closing stdin after the response caused the server process to exit successfully. The implementation drains remaining stdout during shutdown, discards stderr, and does not print raw RPC errors or unrelated response fields.

## Observed response shape

`account/rateLimits/read` succeeded on both installed versions and returned both the legacy view and the newer multi-limit view.

The `0.142.5` response had these top-level keys:

```text
rateLimitResetCredits
rateLimits
rateLimitsByLimitId
```

The `0.160.0` response also included:

```text
accountId
ordinaryUsageAllowed
rateLimitUpsell
```

In both versions, `rateLimits` was a single snapshot object. The observed `rateLimitsByLimitId` value was an object keyed by `codex`, whose value was a snapshot. Snapshot metadata included `limitId`, `limitName`, `normalModelSlug`, `planType`, `credits`, `individualLimit`, `rateLimitReachedType`, and `spendControlReached`, alongside its window entries.

This account returned two window entries, `primary` and `secondary`. Each had numeric `usedPercent`, `windowDurationMins`, and `resetsAt` fields. The observed durations were 300 and 10080 minutes; those values are recorded as observations only and are not used to infer a window's meaning. Other fields can be absent, and parsing treats any snapshot property with a numeric `usedPercent` as a window so additional window slots do not require code changes.

The real account response was not saved as a fixture. `fixtures/rate-limits/` contains synthetic examples for the multi-ID/new representation and the legacy single-snapshot representation. No account identifier or credential is included in a fixture. Tests inject an in-memory redaction marker to check that unrelated account metadata is not serialized, and verify that the new view takes precedence, unknown fields are ignored, arbitrary slots are retained, and missing duration/reset fields remain absent.

## Sanitization

The probe outputs the CLI version, selected command, source representation, `ordinaryUsageAllowed` when present, and the discovered windows (`limitId`, `limitName`, slot, usage, duration, and reset timestamp). It omits `accountId`, account metadata, credentials, and all unknown fields. The raw response and authentication material are not written to disk or logs.

## Findings versus assumptions

- Both common windows happened to be present for this account, but neither is required by the parser.
- The observed 300-minute primary and 10080-minute secondary durations match familiar examples; the implementation does not attach duration meaning to either slot.
- The legacy `rateLimits` field was a single snapshot, while `rateLimitsByLimitId` was a map keyed by limit ID. The parser supports both and prefers a nonempty multi-limit map.
- The `ordinaryUsageAllowed` field was absent from the `0.142.5` response and present in the `0.160.0` response, so it is optional.
- Only one limit ID (`codex`) was observed in the real account response; the fixture test covers multiple IDs.

## Reusable adapter and CLI verification (2026-10-05)

The Phase 2 adapter is now reusable from `codex-app-server`: `CodexLocator` selects PATH or `CODEX_PACE_CODEX`, `CodexAppServerClient::connect` checks version/help and completes `initialize` plus `initialized`, and each `read_rate_limits` call uses a fresh numeric request ID. `AppServerProcess` owns the child and stdio transport. Stdout is consumed as newline-delimited JSON; notifications and responses for other IDs are skipped until the matching response arrives. Invalid JSON, EOF/process exit, timeout, RPC errors, authentication errors, and shutdown timeout become sanitized errors. Stderr is drained separately and discarded so it cannot corrupt the protocol or CLI JSON. Closing stdin is used for clean shutdown, with a bounded wait and kill-on-drop fallback.

On this machine, this turn retested both authenticated installations through `codex-pace status --json`, `status`, `refresh`, and `doctor`:

| Selected executable | Version | App Server command | Read result |
| --- | --- | --- | --- |
| PATH npm shim | `codex-cli 0.142.5` | `codex app-server --stdio` | succeeded; JSON valid |
| Desktop binary | `codex-cli 0.160.0` | `codex app-server --stdio` | succeeded; JSON valid |

Both returned `rateLimitsByLimitId` with one observed limit ID (`codex`) and two windows: `primary` at 300 minutes and `secondary` at 10080 minutes. This is an account observation, not a parser or product assumption. The real response was parsed in memory only; no account values, IDs beyond the public limit key, reset timestamps, or raw response were saved to a fixture or log. The existing sanitized synthetic fixtures exercise multiple IDs, arbitrary slots/durations, missing fields, additive fields, and legacy fallback.

## Normalization, calculations, and CLI behavior

The adapter emits a `pace_core::QuotaSnapshot`, preferring a nonempty `rateLimitsByLimitId` map and otherwise parsing the legacy single-snapshot/map form. Only quota fields are retained. Window keys use `(limit_id, slot)`; the primary/secondary names are protocol slots and do not imply a duration. Missing `ordinaryUsageAllowed` remains `None` and does not imply blocked or exhausted status.

`pace-core` calculates time progress from `resetsAt - duration`, clamps elapsed progress to 0–100%, and provides pace delta, ratio (after the 2% minimum elapsed threshold), sustainable remaining ratio, linear projected total, reset countdown, and SPARE/ON_TRACK/AHEAD/FAST classification. Missing, invalid, or expired inputs produce an unavailable reason and null metrics. The CLI reads live data for each command; status and refresh do not use a cache or persist history. `doctor` uses the bundled `pace-storage` implementation to create a temporary database, write and read one sanitized sample snapshot, then remove the file; no external SQLite executable is required.

This cycle verified both real Codex versions and the PATH `pace-probe`. It did not verify desktop UI, background refresh, persistent SQLite history, or BASE-VERIFIED. No credentials or account-specific raw response are part of the repository.

## Phase 5 quality analysis (2026-10-08)

`pace-core::analyze_snapshot` compares a current sanitized snapshot with explicitly supplied earlier snapshots. It reports bucket appearance/disappearance, duration changes, reset-anchor changes, probable quota resets, stale observations, and repeated sliding reset anchors. A sliding anchor requires three matched observations with two intervals where the reset timestamp advances approximately with sample time while usage remains zero or materially unchanged. Stale, uncertain-anchor, and backend-changed samples retain valid usage/countdown but suppress pace-derived values and classification. Reset detection is reported separately and does not prove blocked or restored account status.

The core is deterministic with injected `now` and configurable thresholds. Invalid configuration, non-finite/out-of-range usage, missing duration/reset, invalid duration/timestamps, and expired resets have explicit unavailable results; non-finite values serialize as null. The current CLI still passes no history because it is not wired to storage, so it can report current-snapshot quality/staleness but cannot detect cross-snapshot changes. Synthetic unit cases cover these rules. No protocol field or App Server launch behavior changed in this phase.

## Local history storage (2026-10-09)

Phase 7 added a SQLite store with `user_version` migration, transactional window-row upserts, bounded snapshot history queries, and retention cleanup. Schema data is limited to timestamps, quota-window identifiers/labels, usage, optional duration/reset time, and data-quality state. Reopening the database preserves samples. The live desktop refresh service uses this storage; CLI commands remain stateless. The database stores no raw App Server response, account ID, model slug, or credentials.

## Desktop protocol integration (2026-10-09)

The Tauri desktop startup and scheduled/manual refresh use the same locally detected Codex executable and App Server invocation verified by the adapter. Status values are produced by `pace-core`; the desktop does not parse protocol JSON or recalculate pace in TypeScript. Live snapshots and quality states are persisted in SQLite. A local development run connected successfully and wrote rows with qualities including `reliable` and `anchor_uncertain`. No usage percentages, reset timestamps, account identifiers, or raw response are recorded here. Tray lifecycle still needs manual Windows interaction checks.

## Desktop history, notifications, MCP, and release build (2026-10-09)

No Codex App Server protocol change was required for the desktop or MCP. Each current-data request still starts the locally detected executable using the advertised `app-server --stdio` form, initializes it, reads `account/rateLimits/read`, and shuts down the child. The desktop stores only sanitized quota snapshots/quality in local SQLite. The history endpoint reuses the persisted quality state; the chart's even-use reference comes from elapsed progress computed in `pace-core`.

The optional `codex-pace-mcp` executable uses the same adapter/core and offers three read-only tools: `get_codex_pace`, `get_codex_windows`, and `get_codex_pace_history`. Local stdio smoke tests showed the official Rust MCP SDK negotiating the 2025-11-25 `initialize`/`notifications/initialized` flow and the 2026-07-28 `server/discover` flow. Both listed the same tools. A 2025-era `get_codex_pace` call against the currently authenticated Codex executable succeeded and returned structured content for two windows; the returned quota values were not printed to the report or persisted as a fixture. The 2026-era live tool call was not run; discovery and tool listing were verified there.

`tauri build --bundles nsis` produced an x64 release executable and NSIS installer. The release executable was launched directly (not installed); it stayed running, connected, and wrote to the expected local SQLite database. This confirms release startup and acquisition only. Windows notification delivery requires an installed-app context and was not verified by this direct launch. Tray actions, installer/uninstaller behavior, Windows 10 compatibility, and sleep/offline recovery are still manual checks.

## Reset-credit details and dashboard (2026-11-20)

The Codex App Server response schema defines `rateLimitResetCredits` as an optional summary with an authoritative `availableCount` and optional `credits` detail rows. A `null`/omitted `credits` value means the count is known without per-credit details; an empty array is distinct from a populated list. The server may cap the detail list below the count. Detail rows include `resetType`, `status`, `grantedAt`, and nullable `expiresAt`; a null expiry means the credit does not expire. The [upstream response schema](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/schema/json/v2/GetAccountRateLimitsResponse.json) describes these fields.

Live verification on 2026-11-20 used the installed PATH `codex-cli 0.142.5` and the desktop-bundled `codex-cli 0.169.0-alpha.11.1`; both advertised and launched as `codex app-server --stdio`, completed the existing JSON-RPC handshake, and returned `account/rateLimits/read`. The PATH version returned a reset-credit count with `credits: null`; the desktop version returned per-credit rows with `codexRateLimits`, `available`, `grantedAt`, and `expiresAt`. Exact account counts and timestamps were not recorded. The earlier 0.160.0 compatibility verification remains historical evidence; this installation has since updated to 0.169.0-alpha.11.1.

The adapter normalizes only the count, reset type/status when present, grant timestamp, and expiry. Missing type/status labels do not discard an otherwise usable expiry row; the UI uses a generic label. It discards each opaque credit `id`, title/description, account identifiers, and unknown fields. Missing counts remain unavailable rather than zero. Missing detail lists remain unavailable rather than “no resets”; nullable expiry is preserved separately from an omitted expiry. The dashboard shows the count and any rows returned, explains when details are absent or partial, and formats timestamps in the selected display language. A fixture uses synthetic identifiers to verify that IDs cannot enter sanitized output.

The dashboard also places the active-project/session panel after the quota cards, reset-credit information, and update footer. This is presentation-only; session acquisition and quota calculations are unchanged.

For Tauri quota refresh, executable selection now prefers the newest Codex Desktop bundled `codex.exe` under `%LOCALAPPDATA%\OpenAI\Codex\bin` when one is present, because the current desktop App Server returned per-credit expiry rows while PATH 0.142.5 returned count-only data. A process-scoped `CODEX_PACE_CODEX` override takes precedence; PATH is the fallback when no Desktop executable is found. The CLI and `pace-probe` retain their PATH-first behavior. The selected executable's version and help are inspected at runtime; this preference does not hard-code protocol syntax or a Codex version.
