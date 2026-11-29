# Codex Cat (optional Windows companion)

Codex Cat is an optional presentation window in the Codex Pace desktop process. It uses the same pace-core snapshot as the Dashboard and Tray; it does not create another Codex App Server client or polling timer.

## Current PET-02 behavior

- The pet window is created only when requested from the system tray, and it starts hidden.
- The tray has one pet visibility option. It says **Show Codex Cat** while hidden and **Hide Codex Cat** while visible; selecting it toggles the window. Closing the pet also hides it and returns the menu label to **Show Codex Cat**. The window is borderless, transparent, topmost, and skipped by the taskbar. Topmost currently applies over other applications too.
- Drag any part of the pet window to move it. The whole content tree is a Tauri drag region, and the pet capability grants the required `start-dragging` permission. Its logical position, display scale, and monitor name are saved locally in `pet-window.json` beside the desktop settings. On restart, the position is restored to the saved display when available and clamped to that display's work area; if that display was removed, an available display is used.
- Hiding the pet does not stop quota monitoring. Use **Reset Pet Position** to center and show it, and the existing **Quit** tray item to exit Codex Pace.
- The display uses the bundled `Pace` plush mint cat animation atlas on a fully transparent window and content canvas. The source sheet is RGBA with transparency; the temporary rose-pink chroma background was removed from the final art. A still PNG is used when the atlas or manifest cannot load.
- The validated manifest maps the shared semantic state to `idle`, `waiting`, `failed`, `review`, `jumping`, or a one-shot `waving` reset celebration. It does not calculate quota values. The character includes idle, running, waving, jumping, failed, waiting, work, review, and 16-look direction animation rows. It rotates among compatible task or quota-state actions roughly every 14 seconds, with reset celebration kept as its own one-shot. Sprite speed is reduced to 3–3.5 frames per second (from 5.5–8.3). Disabling the animation preference pauses the sprite; hidden webviews also pause their animation and action rotation.
- Animation assets are local to the application. No image generation or network request runs at application launch.
- The Pet window is optional and not shown at startup. If Tauri cannot create it, the error is logged and the Dashboard, Tray, CLI, and monitoring continue.

## Current limits

The drag permission and single visibility toggle are implemented. The webview and pet canvas are configured transparent; visual appearance, drag/toggle behavior, multi-monitor/DPI changes, monitor removal, sleep/resume, and restart recovery still require manual Windows 10 acceptance. Automated checks cover safe work-area clamping, including negative monitor origins. Windows 11 is not a required test target; other Windows releases remain a compatibility goal. macOS and Linux are deferred. The final transparent atlas was validated at 1536 × 2288 RGBA, 8 × 11 cells; it has no validation errors and zero chroma-fringe pixels. One isolated opaque chroma-key pixel is reported in a direction-review cell and should be considered in final visual review.

The local PET-03 renderer and artwork are implemented. Three low-alpha magenta fringe pixels were color-decontaminated while preserving alpha; the refreshed atlas validator reports zero chroma leaks/fringes and no warnings, and the Pets API structural preflight passes. After visual approval, the same atlas was uploaded through Pets, a custom pet named `Pace` was created, and `select_pet` plus `list_pets` verified it is active in ChatGPT Work.

The Pets API available to this task manages ChatGPT Work pets. Codex Desktop separately supports importing the artwork through `codex://pets/install` with `name`, HTTPS `imageUrl`, optional `description`, and `spriteVersionNumber`; this imports the sprite but does not link quota data. The documented desktop pet states are Codex chat activity states (Running, Needs input, Ready, Blocked); neither the install deep link nor the available Pets operations accept live usage, pace, or reset values. Directly injecting metrics into that built-in pet is therefore unsupported by the documented interfaces and would require modifying Codex Desktop, which is outside this project's scope.

## Local task display bridge

The pet can show the current task's short title and activity state through Codex lifecycle hooks. This is an optional integration enabled in Codex Pace settings. It adds command hooks to the user's `%USERPROFILE%\\.codex\\hooks.json` while preserving existing JSON entries, and writes the small state file under `%LOCALAPPDATA%\\CodexPace\\codex-task-state.json`.

The hook listens for `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `Stop`, `Interrupt`, `SessionStart`, and `SessionEnd`. It stores only the first prompt line (up to 96 characters, with common bearer/API token forms redacted), a state, and a timestamp. It does not read the transcript file, persist the full prompt, store raw session IDs, or send task data over the network. It keeps up to 16 session records in one local state file, keyed by a one-way SHA-256 fingerprint of each session ID, and serializes concurrent hook writes with a local file lock. SessionEnd removes only that session. When several records are fresh, the pet rotates their title and status every eight seconds; one task keeps the existing single-task presentation. The PowerShell script is kept ASCII-only, reads redirected input as UTF-8, and writes state as UTF-8 so Windows PowerShell 5.1 preserves Chinese titles. On startup, Codex Pace refreshes the script file only when its hooks are already present in the user's configuration; it leaves `hooks.json` unchanged.

After enabling, restart or reload Codex Desktop if needed, run `/hooks`, and review/trust the Codex Pace hook. Codex requires explicit review of non-managed hooks before they run; Codex Pace does not bypass that trust gate. The task and activity hooks run asynchronously so they do not hold up task submission. `SessionEnd` is synchronous as required by Codex and uses a three-second timeout. If hooks are untrusted, unavailable, or not yet triggered, the pet shows “Waiting for a Codex task”. Each Codex Pace update refreshes the installed hook script on app startup if the hook bridge is already configured.

The App Server remains the source for quota and pace. Hooks provide task title/activity only; they do not affect quota state, monitoring, or pet semantic state. Task activity selects existing work/review/idle/failed clips for running, needs-input, ready, or interrupted states. The saved pet-animation preference is enabled by default and may override Windows reduced-motion for the pet sprite; disabling it restores static presentation.

The created pet is active in ChatGPT Work, while Codex Pace bundles and renders the same local atlas independently. Codex Pace's own companion window can display selected-window usage; remaining acceptance includes running that native window on Windows 10 and resource/reduced-motion behavior. PET-04 will add the remaining pet interactions and preferences. The pet remains optional and does not change base-product completion.

Version 0.1.3 historical Windows x64 artifact: `target/release/bundle/nsis/Codex Pace_0.1.3_x64-setup.exe`. The live pet window has not yet been visually accepted in the built app.

## Version 0.1.4 animation update

Task activity and quota-derived pet states now rotate through suitable existing atlas actions about every 14 seconds. The sprite frame rate is 3–3.5 FPS, reduced from the previous 5.5–8.3 FPS. The reset celebration remains a dedicated one-shot, resting remains idle. Disabling the saved animation preference pauses sprite movement. The visual change does not alter semantic pet states or quota calculations. Version 0.1.4 verification: 12 UI tests passed; TypeScript, ESLint, Vite production build, Rust format/check/test/Clippy passed; the x64 NSIS installer built successfully. The live animation timing still needs confirmation in the installed pet window.

## Version 0.1.5 task-title encoding fix

The Windows PowerShell 5.1 hook now reads its UTF-8 state file explicitly instead of using the system ANSI default. State records carry a schema version; titles from legacy records are temporarily suppressed rather than reusing potentially corrupted text. A newly submitted prompt repopulates the title, and later task events preserve it. Existing Codex hook configuration is unchanged.

Verification: the synthetic Chinese title survived `UserPromptSubmit` followed by `PreToolUse` under Windows PowerShell 5.1; a legacy state was migrated with its title cleared. Rust workspace tests (48), format, check, and Clippy passed; UI tests (12), TypeScript, ESLint, and the x64 NSIS package passed. Installer: `target/release/bundle/nsis/Codex Pace_0.1.5_x64-setup.exe`.

## Version 0.1.6 in-place Windows upgrade

The NSIS template is pinned to Tauri CLI 2.12.1. Upgrading a current-user NSIS installation now skips the uninstall page and writes the new files to the previous installation path. Migration from a legacy WiX install still runs its uninstaller. The app identifier and `currentUser` installation scope are explicit and stable. The generated x64 NSIS script contains this upgrade guard, and the installer compiled successfully. The upgrade flow was not run against an existing installation.

## Version 0.1.7 multi-task status rotation

Codex hook events now update separate per-session records, keyed by a one-way SHA-256 fingerprint rather than a raw session ID. Hook writes use a local lock to avoid concurrent sessions overwriting one another; SessionEnd removes its own record. The pet rotates the displayed title and activity status every eight seconds when multiple fresh tasks exist. Single-task display is unchanged.

Verification: Windows PowerShell 5.1 integration covered two concurrent session records, UTF-8 Chinese titles, removal of only the ended session, legacy-state migration, and absence of raw session IDs in the state file. Rust workspace tests (49), format, check, and Clippy passed; UI tests (13), TypeScript, ESLint, Vite build, and x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.7_x64-setup.exe`.

## Version 0.1.8 quota readouts

The floating pet displays all windows in the presentation snapshot, with duration-derived labels and usage percentages, instead of only the summary-selected window. This shows both the 5-hour and weekly windows when the account provides them, while preserving dynamic window durations and limit IDs.

Verification: unit tests cover Chinese and English labels for 5-hour, weekly, dynamic, and missing-duration windows. Rust workspace check, all 49 Rust tests, format, and Clippy passed; UI tests (14), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.8_x64-setup.exe`.

## Version 0.1.9 stable task display

When multiple session records exist, rotation now ignores entries with an empty task title if any titled tasks are available. This prevents an idle SessionStart record from replacing a visible task with blank content. When no titled task exists, the latest status remains available as a fallback.

Verification: UI tests cover title filtering, fallback status selection, and normal task rotation. Rust workspace check, all 49 Rust tests, format, and Clippy passed; UI tests (15), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.9_x64-setup.exe`.

## Version 0.1.10 settings save behavior

Saving settings closes the settings panel after a successful update. If saving fails, the panel remains open and the existing error message is shown.

Verification: Rust format, workspace check, all 49 tests, Clippy with warnings denied, UI tests (15), TypeScript, ESLint, Vite build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.10_x64-setup.exe`.

## Version 0.1.11 project names

The hook reads the session `cwd`, finds the containing Git root when available, and otherwise uses the working directory's final folder name. Only that project name is stored alongside each task; the full working-directory path is not persisted. The pet shows the project name before the task title when one is available.

Verification: Windows PowerShell 5.1 hook integration covers project-name extraction for two sessions and verifies that full paths are absent from persisted state. Rust workspace tests (49), format, check, and Clippy passed; UI tests (15), TypeScript, ESLint, Vite build, and x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.11_x64-setup.exe`.

## Version 0.1.12 information panel size

The floating pet window now opens at 230×360 logical pixels (previously 190×280), and task titles can use up to five lines. This gives project names, task status, and all quota-window readouts more room without changing their rotation or monitoring behavior.

Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (15), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.12_x64-setup.exe`.

## Version 0.1.13 quota time progress

Each pet quota row now displays both usage and elapsed-time percentages, using `analysis.elapsedFraction` from the pace-core presentation snapshot. If the core does not provide valid time progress, the pet shows an unavailable label instead of `0%`. Window names remain duration-derived, and the limit name/ID is retained.

Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (16), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.13_x64-setup.exe`.

## Version 0.1.14 wider information panel

The floating pet window opens at 340×360 logical pixels (minimum 300×300), giving quota rows more horizontal room so usage, time progress, and limit identifiers wrap less often.

Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (16), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.14_x64-setup.exe`.

## Version 0.1.15 content-aware pet window

The pet window now expands vertically when its measured content exceeds the default 360 logical pixels, up to the display's available height with a 40-pixel margin. At that display limit, the content area can scroll instead of clipping the bottom. The root uses safe vertical alignment so oversized content remains reachable from the top.

Verification: format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (17), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.15_x64-setup.exe`.

## Version 0.1.16 active project dashboard

The main dashboard identifies the project belonging to the most recently updated active task and lists only active sessions from that same project. `running` and `needsInput` count as active; completed (`ready`) and interrupted sessions are excluded. The list is refreshed from the existing local hook state every 1.5 seconds. If task hooks are not installed, the dashboard identifies that and links to Settings.

Verification: Rust format, workspace check, all 49 Rust tests, Clippy with warnings denied, UI tests (19), TypeScript, ESLint, Vite production build, and Windows x64 NSIS packaging passed. Artifact: `target/release/bundle/nsis/Codex Pace_0.1.16_x64-setup.exe`.

## Version 0.1.17 active sessions dashboard

The dashboard lists all running and input-needed sessions across projects, grouped by project and ordered by recent activity. Sessions without a project name remain visible in an unnamed-project group. Ready and interrupted sessions are omitted. Automated UI and Rust checks passed, and the Windows x64 NSIS installer was built successfully at `target/release/bundle/nsis/Codex Pace_0.1.17_x64-setup.exe`.
## Version 0.1.18 session detail

Active-session cards show the session name (first submitted prompt), the current prompt title when it differs, and the latest assistant reply from the Codex `Stop` hook. The local hook store retains a credential-redacted excerpt up to 400 characters; it does not parse transcript files. Windows PowerShell hook integration, Rust parsing, UI tests (19), TypeScript, ESLint, Vite production build, workspace check, all 49 Rust tests, Clippy with warnings denied, and formatting passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.18_x64-setup.exe`.

## Version 0.1.19 Codex-native session names and latest messages

Active-session cards display Codex's own thread title (the stored `name`, falling back to Codex's `title`), the user's latest question, and the latest Codex reply. The hook state continues to store only credential-redacted excerpts, up to 800 characters for the question and 400 for the reply; raw session IDs are not persisted. The installed App Server's `thread/list` returned no rows on this machine, so title lookup uses a read-only query of only `id`, `name`, and `title` from Codex's latest local `state_*.sqlite`. A live check matched all four active hook sessions. Format, offline workspace check, Clippy with warnings denied, all 51 Rust tests (the live title lookup was also run separately), 19 UI tests, TypeScript, ESLint, Vite production build, and graph update passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.19_x64-setup.exe` (SHA-256 `ADE5912EDBBBA75E7FB40FC1EEE909DA7A1E116C098A5A1A123FF91316E5333B`).

## Version 0.1.20 preserve previous session messages

`SessionStart` and hook events with empty prompt fields now preserve the last non-empty prompt and response for the same session, instead of replacing them with blank values. This lets the dashboard and pet keep showing the most recent known question and reply while a new one is not available yet. The Windows PowerShell 5.1 integration test verified preservation across session start and a prompt event without text. Formatting, offline workspace check, Clippy with warnings denied, all 51 Rust tests, 19 UI tests, TypeScript, ESLint, Vite production build, and `git diff --check` passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.20_x64-setup.exe` (SHA-256 `395753D86C2DE9FE131A3094EB9605A2C1058220DAAA8FB1A71B0673761F7B03`).

## Version 0.1.21 recover previous messages for active sessions

When hook excerpts are blank, the dashboard uses the matching Codex thread ID and the Codex Desktop App Server `thread/read` response to recover the latest user message and final assistant reply. Retrieved text is credential-redacted, truncated to the existing display limits, and cached only in memory. Live verification read both message types for all three matched active sessions without printing any message content. Format, offline workspace check, Clippy with warnings denied, all 52 Rust tests, 19 UI tests, TypeScript, ESLint, Vite production build, graph update, and `git diff --check` passed. Windows x64 NSIS packaging succeeded: `target/release/bundle/nsis/Codex Pace_0.1.21_x64-setup.exe` (SHA-256 `DC03BD1F419DAF6AE9AD4D1CF618B36B2B3BB1C6932223A2595C867334CCBF96`).

## Version 0.1.22 compact transparent pet window

Version 0.1.22 reduced the pet window from 340 logical pixels wide and a 360-pixel minimum height to 260 pixels wide and content-driven height (180-pixel minimum), and reduced the sprite from 108×117 to 86.4×93.6 logical pixels. The 0.1.22 Windows x64 installer was 6,915,974 bytes with SHA-256 `BF0B1DB7719EB6D0E5FB7A6152A170AA93EE13145C29B4EB711F5F615438D0F7`. Its tests and build passed, but it did not preserve the cat's intended display size. Version 0.1.23 restores the original sprite size while retaining the compact window.

## Version 0.1.23 preserve cat size in compact window

Restored the animated and still cat display to its original 108×117 logical pixels. The compact 260-pixel-wide, content-sized transparent window remains, so only the surrounding transparent window area is reduced. Added a regression assertion for the original sprite dimensions. Verification passed: 20 UI tests, TypeScript, ESLint, Vite production build, `cargo fmt --all -- --check`, offline workspace check, 52 Rust tests (2 local-state live tests ignored), Clippy with warnings denied, Graphify update, and `git diff --check`. Windows x64 NSIS packaging succeeded at `target/release/bundle/nsis/Codex Pace_0.1.23_x64-setup.exe` (6,916,605 bytes; SHA-256 `1B901C94973CD309F3F91E495E9D7F5F146AB9ADF7E012C334B55243A2892511`). This installer supersedes 0.1.22. It has not been installed for visual acceptance.

## Version 0.1.24 content-sized information panel

The floating window now grows to the full measured content height without a screen-height cap or an internal scrollbar. The information panel can show all of its content; the cat remains 108×117 logical pixels and the compact 260-pixel width is unchanged. The pet root uses natural height and visible overflow so the resize observer can measure and fit the window. Verification passed: 20 UI tests, TypeScript, ESLint, Vite production build, Rust formatting, offline workspace check, 52 Rust tests (2 local-state tests ignored), Clippy with warnings denied, Graphify update, and `git diff --check`. Windows x64 NSIS packaging succeeded at `target/release/bundle/nsis/Codex Pace_0.1.24_x64-setup.exe` (6,915,665 bytes; SHA-256 `FF2DDC1C93BB1B80A99E89A17A4A429455E9E23AC4BDD4C398D9F9294697C3A0`). The package has not been installed for visual acceptance.
