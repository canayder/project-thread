# Building Notecluster

Notecluster is a [Tauri](https://tauri.app) app. The page and the canvas are in `src`, in TypeScript and React. Storing, grouping, reminders and speech are in `src-tauri`, in Rust.

## Running it

Install Node.js and the [Rust toolchain](https://www.rust-lang.org/tools/install). Windows development also requires the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Desktop development with C++ workload and the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Then run:

```powershell
npm.cmd ci
python scripts/get_onnxruntime.py
npm.cmd run tauri dev
```

The Python script gets the files that run the language model, and is only needed once.

Notes are stored in a SQLite database in the operating system's application-data directory.

The tests of the page run with `npm.cmd test`, and those of the rest with `cargo test` in `src-tauri`.

## What someone new sees

The first time the app runs with no groups and fewer than ten notes, `src-tauri/src/examples.rs` puts three example groups on the canvas, and the page explains itself until the canvas has been opened. These texts, in `src/words.ts` and `examples.rs`, are in Turkish when Windows is, and in English otherwise. To see it again, close the app and move its database elsewhere.

## The two models

| For | Model | Size |
| --- | --- | --- |
| What a note is about | [EmbeddingGemma](https://huggingface.co/onnx-community/embeddinggemma-300m-ONNX) | about 200 MB |
| Speech to text | [Nemotron 3.5 ASR](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b) in a [compressed form](https://huggingface.co/onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4) | about 790 MB |

Both run on the computer itself. The app downloads the first one shortly after it is first opened, and groups notes by the words they share until then. It offers the second one when someone first presses the microphone. That one is only in memory while someone talks and for two minutes after, so it doesn't slow down opening the app.

## Changing how notes are compared

The files in `src-tauri/meaning` are part of how notes are compared. After changing one of the text files there, set `NOTECLUSTER_MODEL` to the model's folder and `ORT_DYLIB_PATH` to ONNX Runtime, and run `cargo test make_built_in -- --ignored` in `src-tauri`.

## Trying speech to text without a microphone

Set `NOTECLUSTER_MICROPHONE` to a WAV file with one channel of 16-bit samples, and the app hears that instead. `src-tauri/voice` has two, made with the [Piper](https://github.com/OHF-Voice/piper1-gpl) voices [Alba](https://datashare.ed.ac.uk/handle/10283/3270) (CC BY 4.0) and [Fahrettin](https://github.com/NabuCasa/voice-datasets) (CC0). To test the model on them, set `NOTECLUSTER_SPEECH` to its folder and `ORT_DYLIB_PATH` to ONNX Runtime, and run `cargo test writes_down -- --ignored` in `src-tauri`.

## Windows releases

Merging a pull request into `main` builds Windows installers and publishes them on GitHub Releases. Each release is versioned `1.0.<workflow run number>` and includes both an `.msi` and an `.exe` installer.

The app was called Project Thread up to version 0.1.36. A new installer takes that one off, and its notes and settings stay.

### Microsoft Store

Each release also has an `.msix` package, to upload to the app's submission in [Partner Center](https://partner.microsoft.com/dashboard/products/9N8TSJ2PD5T2/overview). It is not signed, because the Store does that, so it can't be installed by opening it. `src-tauri/store/AppxManifest.xml` describes it, and `scripts/make_package.py` builds it.

The Store version keeps its notes in a place of its own, which Windows deletes together with the app. The first time it starts, it copies the notes, settings and models of an app installed with the installers above. After that, the two don't share anything.

The pictures on its Store page come from `scripts/store_screenshots.py`. To take new ones, run the "Store screenshots" workflow with the id of a "Release Windows app" run of a pull request.

### Icons

After changing `icon.svg` or `icon-small.svg` in `src-tauri/icons`, run `node scripts/make_icons.mjs` to draw all the others.
