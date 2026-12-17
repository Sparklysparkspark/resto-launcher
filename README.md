# Resto Launcher

A small, fast launcher for Windows and macOS. Press **Alt+Space** (Option+Space on a Mac) anywhere and type.

| Type | What happens |
|---|---|
| `report` | Finds files, folders and apps. **Enter** opens; **Ctrl/⌘+Enter** shows it in its folder |
| Tap **Shift** | Previews the selected file (images, PDFs, text, video, folder contents). Tap again to close |
| Drag a result | Drops the file into an email, Slack, a browser upload, anywhere |
| `find report` | Same search, but Enter shows the file in its folder |
| `dhl 1234567890` | Opens DHL tracking for that number. Also `ups`, `fedex`, `usps`, `g`, `maps`, `yt`, plus any you add |
| `250*1.08`, `15% of 80` | Calculator. Enter copies the answer |
| `cal` | This month's calendar. `cal next`, `cal march 2027`, then **← →** to flip months, **↑ ↓** for years. Click a day to copy the date |
| `clip` + space, or **Ctrl+Alt+C** / **⌘⌥C** | Clipboard history. Enter pastes, Ctrl/⌘+S saves an item as a snippet |
| `snip` + space | Browse and paste snippets |
| `;thx` (typed in any app) | Snippet expansion: the keyword is replaced with the snippet text |

Snippet text can include `{cursor}` (where the cursor lands), `{clipboard}`, `{date}` (12/17/2026), `{longdate}` (December 17, 2026) and `{time}`.

Everything is configured in **Settings** (tray/menu-bar icon → Settings, or type `settings`). Changes save automatically.

## Sharing snippets and searches with the team

Settings → Snippets (or Web Searches) → **Export** writes a JSON file to Downloads. Send it around; others use **Import…**. Imports match on keyword, so re-importing an updated pack updates existing snippets instead of duplicating them.

## Installing

Builds are not code-signed yet, so the OS will warn the first time:

- **Windows**: run `Resto Launcher_x.y.z_x64-setup.exe`. If SmartScreen says "Windows protected your PC", click **More info → Run anyway**. Installs per-user, no admin needed. If WebView2 is missing (rare on Windows 10/11), the installer fetches it.
- **macOS**: open the `.dmg` and drag the app to Applications. The first time, right-click the app → **Open**. Settings will then ask for two permissions: **Input Monitoring** (to notice snippet keywords) and **Accessibility** (to paste). Snippet expansion and paste-on-Enter only work after both are on.

**Hotkey clashes:** Alt/Option+Space is also Alfred's and PowerToys Run's default. If another app already has it, Settings → General shows a warning; click the hotkey box and press a different combination.

**Chromebooks:** ChromeOS only runs desktop apps inside its Linux container, which cannot see keystrokes, the clipboard, or files outside shared folders. Snippets, clipboard history and the global hotkey won't work there. A Chrome extension is the realistic route for Chromebook users.

## Development

Needs Node 22+ and Rust (stable).

```sh
npm install
npm run dev        # run with live reload of the frontend
npm test           # JS unit tests (calculator, calendar, search) + Rust unit tests
npm run build      # installer for the current OS, in src-tauri/target/release/bundle/
```

Windows installers are built by GitHub Actions (`.github/workflows/build.yml`): Actions tab → "Build installers" → Run workflow, or push a tag like `v0.1.0`. Download the installers from the run's Artifacts.

### Layout

```
src/                  frontend: plain HTML/CSS/JS, no framework or bundler
  index.html, launcher.js/css    the search bar
  settings.html, settings.js/css the settings window
  lib/calc.js, calendar.js, search.js   pure logic, unit-tested in test/
src-tauri/src/
  main.rs       windows, tray, hotkeys, commands the frontend calls
  settings.rs   settings model and defaults (default web searches live here)
  expander.rs   snippet keyword matching and {placeholder} rendering
  keyhook.rs    system-wide key listening and key sending (macOS: CGEventTap; Windows: rdev + enigo)
  clipboard.rs  clipboard history watcher and store
  files.rs      file/app index and search ranking
```

### How a few things work

- **Snippets**: a listen-only keyboard hook keeps the last few typed characters. When they end with a keyword, the app sends Backspace once per keyword character, puts the snippet on the clipboard, presses Ctrl/⌘+V, moves the cursor to `{cursor}`, then restores the previous clipboard. Expansion pauses while the launcher itself is open.
- **Clipboard history**: polls the OS clipboard change counter every 400 ms (nearly free) and only reads the clipboard when it changes. Items marked as secret by password managers are skipped. Stored in the app data folder (`clipboard.json` + `clips/*.png`).
- **File search**: indexes Desktop, Documents and Downloads (or the folders chosen in Settings) plus installed apps, at startup and every 15 minutes. Type `reindex` to refresh now. Searches run in memory, so they're instant even with 100k+ files.

### Data locations

- Settings: macOS `~/Library/Application Support/com.restoathletic.launcher/settings.json`; Windows `%APPDATA%\com.restoathletic.launcher\settings.json`
- Clipboard history: same folder on macOS; `%LOCALAPPDATA%\com.restoathletic.launcher\` on Windows
