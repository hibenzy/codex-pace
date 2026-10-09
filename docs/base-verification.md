# BASE-VERIFIED acceptance record

**Status: MANUAL ACCEPTANCE REPORTED PASS; BASE-VERIFIED NOT YET RECORDED.** The user reported that the new build no longer flashes a console and that the other listed functions work normally. The exact accepted source still needs a baseline commit/tag identifier; the working tree is dirty. Do not begin PET-01 until the source baseline is identified and all required evidence is recorded.

## Candidate baseline

- Current repository HEAD: `a8bcf575f4a4d32af065bd66fe9920008dbfd4f8`.
- The worktree contains uncommitted project changes, so this HEAD is a reference point, not an exact commit of the current candidate build. No commit or tag was created for this record.
- OS observed in this environment: Windows 10 Enterprise LTSC, version 10.0.19044, build 19044.
- Codex PATH executable: `codex-cli 0.142.5`; its authenticated `pace-probe` App Server read passed during this cycle. Probe output was discarded and no quota values were saved.
- Desktop-bundled Codex `0.160.0` was verified in a previous cycle; it was not re-tested during this acceptance cycle.

## Automated evidence for the current candidate

- `cargo fmt --all -- --check`: passed.
- `cargo test --workspace`: passed, 39 tests. Windows integration coverage includes no-console child launches plus a fake App Server subprocess exercising successful initialize/read/shutdown, unauthenticated RPC, malformed JSON, and process exit before and after initialization. Core boundary tests also cover a backward system-clock jump and 100% usage.
- `cargo check --workspace`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- UI `npm run typecheck`, `npm run lint`, and `npm run build`: passed.
- `actionlint` 1.7.12 on the Windows-only GitHub Actions workflow: passed.
- `tauri build --bundles nsis`: passed; x64 executable and NSIS installer were rebuilt under `target/release`.
- Live release `pace-probe` using PATH Codex 0.142.5: passed. Stdout was discarded; account values were not recorded.
- Live release `codex-pace status --json` using the authenticated account: passed schema-version and nonempty-window validation with 2 windows; quota values were discarded.
- Current release executable: `target/release/codex-pace-desktop.exe`, 12,277,760 bytes, SHA-256 `A92ED12BCAE40E6F9FB8B4E97535C254BC55A39DA9A5D509F24E81AD338B37A1`.
- Current installer: `target/release/bundle/nsis/Codex Pace_0.1.0_x64-setup.exe`, 3,044,622 bytes, SHA-256 `F58D36474CD85731EC3DFB5B52732FED3D69FF53B837E51D5A71C1F6B4C0C421`.
- The current Windows-only CI workflow passed local `actionlint` 1.7.12 validation; its remote GitHub Actions run was not triggered from this dirty worktree.
- The Windows console-flash fix also suppresses the `where.exe codex` executable lookup, which runs on each CodexLocator lookup/refresh. The user installed this candidate and reported that startup and refresh no longer flash and that the remaining listed manual checks work normally.

## Required manual Windows acceptance

| Check | Status | Evidence / notes |
| --- | --- | --- |
| Start installed app and refresh repeatedly without a console flash | PASS (user reported) | User reported “不再闪窗” after installing the latest candidate. |
| Use Tray while Dashboard is closed; open Dashboard and operate tray menu | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |
| Pause/resume monitoring; verify only one scheduler is active | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |
| Disconnect/reconnect network and verify recovery | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |
| Exit App Server and verify a clear error and recovery | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |
| Sleep/resume Windows and verify monitoring recovers | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |
| Clean shutdown and verify child processes stop | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |
| Deliver notifications from the installed app | PASS (user reported) | Covered by “其余功能正常” in response to the full acceptance checklist. |

Do not mark this record BASE-VERIFIED until all required checks pass, their results are recorded, and a commit/tag identifies the verified source. No quota values, account identifiers, raw protocol responses, or credentials belong in this file.
