# Project Thread

A blank page that is always one shortcut away, and remembers what you wrote before.

## Run locally

Install Node.js and the [Rust toolchain](https://www.rust-lang.org/tools/install). Windows development also requires the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Desktop development with C++ workload and the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Then run:

```powershell
npm.cmd ci
npm.cmd run tauri dev
```

Notes are stored in a SQLite database in the operating system's application-data directory.

## Windows releases

Merging a pull request into `main` builds Windows installers and publishes them on GitHub Releases. Each release is versioned `0.1.<workflow run number>` and includes both an `.msi` and an `.exe` installer.

## Using it

The app starts with Windows and waits in the tray. `Ctrl+Shift+Space` opens a blank page from anywhere, and everything you type is saved by itself. Change the shortcut, or stop it starting with Windows, by right-clicking the tray icon.

| Keys | What happens |
| --- | --- |
| `Esc` | Put the page away |
| `Ctrl+1`, `Ctrl+2`, `Ctrl+3` | Open one of the matching notes shown under the page |
| `Alt+Left`, `Alt+Right` | Step to an older or newer note |
| `Ctrl+N` | Start a new page |
| `Ctrl+D` | Delete the note, and `Ctrl+Z` brings it back |

Clearing a page also deletes its note. Deleted notes are erased for good the next time the app starts.
