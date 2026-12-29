# Notecluster

A blank page that is always one shortcut away, and remembers what you wrote before.

## Run locally

Install Node.js and the [Rust toolchain](https://www.rust-lang.org/tools/install). Windows development also requires the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Desktop development with C++ workload and the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Then run:

```powershell
npm.cmd ci
python scripts/get_onnxruntime.py
npm.cmd run tauri dev
```

The Python script gets the files that run the language model, and is only needed once.

Notes are stored in a SQLite database in the operating system's application-data directory.

## Windows releases

Merging a pull request into `main` builds Windows installers and publishes them on GitHub Releases. Each release is versioned `1.0.<workflow run number>` and includes both an `.msi` and an `.exe` installer.

The app was called Project Thread up to version 0.1.36. A new installer takes that one off, and its notes and settings stay.

### Microsoft Store

Each release also has an `.msix` package, to upload to the app's submission in [Partner Center](https://partner.microsoft.com/dashboard/products/9N8TSJ2PD5T2/overview). It is not signed, because the Store does that, so it can't be installed by opening it. `src-tauri/store/AppxManifest.xml` describes it, and `scripts/make_package.py` builds it.

The Store version keeps its notes in a place of its own, which Windows deletes together with the app. The first time it starts, it copies the notes, settings and models of an app installed with the installers above. After that, the two don't share anything.

The pictures on its Store page come from `scripts/store_screenshots.py`. To take new ones, run the "Store screenshots" workflow with the id of a "Release Windows app" run of a pull request.

### Icons

After changing `icon.svg` or `icon-small.svg` in `src-tauri/icons`, run `node scripts/make_icons.mjs` to draw all the others.

## Using it

The app starts with Windows and waits in the tray. `Ctrl+Shift+Space` opens a blank page from anywhere, and everything you type is saved by itself. Change the shortcut, or stop it starting with Windows, by right-clicking the tray icon.

| Keys | What happens |
| --- | --- |
| `Esc` | Put the page away |
| `Ctrl+1`, `Ctrl+2`, `Ctrl+3` | Open one of the matching notes shown under the page |
| `Ctrl+scroll`, a pinch, or `Ctrl+-` | Zoom out from the page to all notes |
| `Alt+Left`, `Alt+Right` | Step to an older or newer note |
| `Ctrl+N`, or the + button | Start a new page, from the page or the canvas |
| `Ctrl+M`, or the microphone button | Talk instead of typing |
| `Ctrl+P`, or the pin button | Keep the window above all others, or stop |
| `Ctrl+D` | Delete the note, and `Ctrl+Z` brings it back |

Hold the half-filled circle and drag sideways to set how see-through the page is. The text and the canvas stay solid. The pin and the transparency are remembered.

On the canvas, scroll to zoom and drag to move around. Click a group to go closer, or a note to open it. `0` shows everything, and `Esc` goes back to the page. Notes are grouped by what they are about, in English, Turkish or a mix of the two. A note in a group keeps its place unless you rewrite it to be about something else, or enough notes about another subject have gathered in the group to form one of their own.

Double-click an empty space to start a group with a title of your own. Loose notes that clearly fit it move there, and so do new ones. A title like "Ideas" says too little, so that group learns from the notes you drag in. An empty group stays until you remove it with its cross.

Click a title to rename the group, and clear it to have it named automatically again. Drag a note to another group, or to an empty space to start a new one. To move several, `Ctrl`+click them or hold `Shift` and draw a box around them. What you name and place yourself stays that way.

Drag a group by its title to move all of it. It keeps its shape and its notes, and stays where you put it. Dropped on another group, it goes to the nearest free place next to it.

Right-click a note to mark it as done or to delete it. A note that is done is faded and struck through, and stays in its place. It no longer reminds you, unless the reminder repeats. The app asks before it deletes a note this way, because that can't be undone. If you have selected several notes, both work on all of them.

Right-click the title of a group, or the space around its notes, for what can be done with all of it:

- **Show as list** puts each note on one line, cut off if it is long. Lines can be clicked, dragged, picked and right-clicked like notes. Each group remembers whether it is a list, and "Show as cards" puts every note back where it was.
- **Copy all notes** puts the title and every note with its date on the clipboard.
- **Export** saves the same as a Word document or, if you choose that under "Save as type", as a text file.
- **Delete cluster** deletes the group and every note in it, for good. The app warns you before it does.

## Notes by voice

Hold `Ctrl+M` or the microphone button, talk, and let go. After a short press it listens until the next one, or until nobody has said anything for a minute. The words appear where the caret is while you talk. Leaving the page also stops it, and the last words still go to the note they were said for.

Speak English or Turkish. The app hears which one it is. Reminders can be spoken too, such as "remind me tomorrow at eleven" or "yarın on birde hatırlat".

Speech is turned into text on your computer, and no sound is kept or sent anywhere. The model for it, [Nemotron 3.5 ASR](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b) in a [compressed form](https://huggingface.co/onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4), is about 790 MB. The app offers to download it the first time you press the button. It is only in memory while you talk and for two minutes after, so it doesn't slow down opening the app.

## Reminders

Write when you want to be reminded anywhere in a note, in English or Turkish:

- "remind me next Saturday", "remind this tomorrow 11am", "remind me in 20 minutes"
- "yarın 11'de hatırlat", "2 saat sonra hatırlat"
- "remind me every Monday at 9", "remind me every other week", "her sabah hatırlat"

The line under the page shows what the app understood, and the x cancels it. Changing the words changes the reminder. Without a time, it is at 09:00. "This Saturday" is the coming one, and "next Saturday" is in the week after this one. Dates are read day first, so 3/2 is 3 February.

A Windows notification appears when it is time. Click it to open the note, or snooze it for 10 minutes, an hour, or until 09:00 tomorrow. The app has to be running in the tray. A reminder missed while it wasn't appears at the next start.

## Checkboxes and lists

Type `/checkbox` or `[]` and a space to give a line a checkbox. Click the box to tick it. `/list`, or `-` and a space, starts a list. `Enter` adds the next item, and `Enter` on an empty one ends the list. Ticking a line also stops a reminder on it, unless the reminder repeats.

## How it knows what a note is about

A small language model, [EmbeddingGemma](https://huggingface.co/onnx-community/embeddinggemma-300m-ONNX), runs on your computer, so notes never leave it. The app downloads the model by itself the first time it runs, which is about 200 MB. Until that is done, notes are grouped by the words they share. Gemma is provided under and subject to the [Gemma Terms of Use](https://ai.google.dev/gemma/terms).

### Links

When a note has a link in it, the app reads the page behind the link and treats the note as being about that page. The canvas and the matching notes show the page's title and site in place of the link. The note itself doesn't change.

The app opens each page once, in the background, after you leave the note or go to the canvas. The site sees an ordinary visit from your computer, without your sign-ins and without anything from your notes. Pages that need signing in can't be read, so those links are grouped by the words in their address. Addresses inside your own network are never opened.

### Changing how notes are compared

The files in `src-tauri/meaning` are part of how notes are compared. After changing one of the text files there, set `NOTECLUSTER_MODEL` to the model's folder and `ORT_DYLIB_PATH` to ONNX Runtime, and run `cargo test make_built_in -- --ignored` in `src-tauri`.

### Trying speech to text without a microphone

Set `NOTECLUSTER_MICROPHONE` to a WAV file with one channel of 16-bit samples, and the app hears that instead. `src-tauri/voice` has two, made with the [Piper](https://github.com/OHF-Voice/piper1-gpl) voices [Alba](https://datashare.ed.ac.uk/handle/10283/3270) (CC BY 4.0) and [Fahrettin](https://github.com/NabuCasa/voice-datasets) (CC0). To test the model on them, set `NOTECLUSTER_SPEECH` to its folder and `ORT_DYLIB_PATH` to ONNX Runtime, and run `cargo test writes_down -- --ignored` in `src-tauri`.

## Deleting notes

Clearing a page also deletes its note. Deleted notes are erased for good the next time the app starts.
