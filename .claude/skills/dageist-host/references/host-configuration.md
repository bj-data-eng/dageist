# Host Configuration

[tauri.conf.json](../../../../crates/dageist-tauri/tauri.conf.json) holds the
bundle identifier, the location of the built view, the main window, the content
security policy and the bundle settings.
[The capability file](../../../../crates/dageist-tauri/capabilities/default.json)
holds the permissions of the windows. A JSON file takes no comment, so this
page holds the reasons that the files cannot hold.

- **Minimum macOS 13.3.** This is the first macOS version whose system WebKit
  is Safari 16.4. Tailwind CSS 4 needs that version for the CSS that it emits.
- **Global API.** The setting `app.withGlobalTauri` injects `window.__TAURI__`.
  Only `@dageist/host` reads it, as the view's boundary requires.
- **The steps window.** `tauri.conf.json` does not hold this window.
  [windows.rs](../../../../crates/dageist-tauri/src/windows.rs) builds it when
  the view asks for it.
- **New windows.** A new window needs its label in the `windows` list of the
  capability file. The label in `windows.rs` must equal it.
