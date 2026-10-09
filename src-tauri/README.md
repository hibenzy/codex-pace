# Codex Pace desktop shell

The Tauri 2 application lives in this directory. Its React frontend is in `../ui`.

From the repository root:

```powershell
Push-Location src-tauri
..\ui\node_modules\.bin\tauri.cmd dev
Pop-Location
```

The Rust backend calls the shared App Server adapter, `pace-core`, and `pace-storage`; the frontend only renders the returned status and invokes refresh/history commands.
