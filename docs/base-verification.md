# BASE-VERIFIED acceptance record

**Status: BASE-VERIFIED for the Windows 10 x64 candidate.** Exact source baseline: commit `4af61fcf55e5cbea76d1389a5a88dcef834eca21`. The manual desktop checklist below is user-reported acceptance; this environment did not independently replay native tray, sleep/resume, or notification interactions. Windows 10 is the required validation target; separate Windows 11 testing is not required. Compatibility with other Windows releases remains an implementation goal.

## Candidate baseline

- Source baseline commit: `4af61fcf55e5cbea76d1389a5a88dcef834eca21` (`Complete Windows desktop reliability baseline`). The release executable and installer were built from this source tree; the following verification-record edit changes documentation only.
- The two untracked `chatgpt2codex*.txt` files are private user files and were excluded from the baseline commit. No credentials or account response data were committed.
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
- Fault/boundary coverage for Phase 19 includes a missing executable, unauthenticated RPC, unavailable/early-exit App Server, malformed JSON, bucket appearance/disappearance, changed reset anchors, system-clock rollback, and 100% usage. Network recovery, App Server exit/recovery, sleep/resume, shutdown, and notifications are user-reported manual checks below.
- Pace calculations use Unix epoch seconds and do not convert to local time. The only frontend local-time conversion is the “Updated” label. A system timezone/DST switch was not performed; it does not change the epoch-based elapsed-time calculation. Windows wall-clock rollback is covered by a deterministic injected-time test.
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

## Platform limits

- Windows 10 Enterprise LTSC 10.0.19044 is the only Windows version locally observed in this run. The user-reported installed-app acceptance applies to that installation. Windows 11 testing is outside the required acceptance scope.
- The NSIS installer was built but not installed/uninstalled in this verification pass. Installer/uninstaller behavior remains unverified.
- Phase 19's automated scenarios and user-reported runtime scenarios are recorded above. A real system timezone/DST transition was not simulated; epoch-based pace calculations are independent of local timezone.
- The installer is unsigned. No remote CI run was performed.

No quota values, account identifiers, raw protocol responses, or credentials belong in this file.
