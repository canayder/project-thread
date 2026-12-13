# Project Thread

A lightweight, local-first notebook for fast capture and connected recall.

## Run locally

Install Node.js and the [Rust toolchain](https://www.rust-lang.org/tools/install). Windows development also requires the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Desktop development with C++ workload and the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Then run:

```powershell
npm.cmd ci
npm.cmd run tauri dev
```

Notes are stored in a SQLite database in the operating system's application-data directory.

## Windows releases

Merging a pull request into `main` builds Windows installers and publishes them on GitHub Releases. Each release is versioned `0.1.<workflow run number>` and includes both an `.msi` and an `.exe` installer.

## Current slice

- Capture and edit notes with `Ctrl+Enter`; `Esc` cancels editing.
- Search saved notes and see matching notes as you type.
- Keep created and modified timestamps on-device in SQLite with FTS5 indexing.
